package online.forked.wisprfree.dictation.secrets

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val BLOB_NAME = "ai-key.bin"
private const val FORMAT_VERSION: Byte = 1
private const val IV_BYTES = 12
private const val TAG_BITS = 128
private const val TAG_BYTES = 16
private const val MAX_KEY_BYTES = 4096
private const val MAX_BLOB_BYTES = 1 + IV_BYTES + MAX_KEY_BYTES + TAG_BYTES
private const val TRANSFORMATION = "AES/GCM/NoPadding"

/** Supplies the AES key that seals the stored API key. Production uses Android Keystore. */
internal interface VaultKeySource {
    fun key(): SecretKey
    fun delete()
}

private class AndroidKeystoreKeySource : VaultKeySource {
    override fun key(): SecretKey {
        val keyStore = keyStore()
        (keyStore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return generator.generateKey()
    }

    override fun delete() {
        val keyStore = keyStore()
        if (keyStore.containsAlias(KEY_ALIAS)) keyStore.deleteEntry(KEY_ALIAS)
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val KEY_ALIAS = "wispr_free_ai_key"
    }
}

/**
 * Stores the AI provider key encrypted with AES-GCM. The key never leaves Android Keystore;
 * the encrypted blob lives in the app's files directory. Neither the key nor a decryption
 * failure message is ever logged or put into an exception message.
 */
class KeyVault internal constructor(
    private val file: File,
    private val keys: VaultKeySource,
) {
    constructor(context: Context) : this(
        File(context.filesDir, BLOB_NAME),
        AndroidKeystoreKeySource(),
    )

    fun save(key: String) {
        require(key.isNotBlank()) { "API key is empty" }
        val plain = key.toByteArray(Charsets.UTF_8)
        try {
            require(plain.size <= MAX_KEY_BYTES) { "API key is too long" }
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, keys.key())
            val iv = cipher.iv
            require(iv.size == IV_BYTES) { "unexpected IV length" }
            val sealed = cipher.doFinal(plain)
            val blob = ByteArray(1 + iv.size + sealed.size)
            blob[0] = FORMAT_VERSION
            System.arraycopy(iv, 0, blob, 1, iv.size)
            System.arraycopy(sealed, 0, blob, 1 + iv.size, sealed.size)
            writeAtomically(blob)
        } finally {
            plain.fill(0)
        }
    }

    fun load(): String? {
        val blob = readBounded() ?: return null
        if (blob.size < 1 + IV_BYTES + TAG_BYTES || blob[0] != FORMAT_VERSION) return null
        val iv = blob.copyOfRange(1, 1 + IV_BYTES)
        val sealed = blob.copyOfRange(1 + IV_BYTES, blob.size)
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, keys.key(), GCMParameterSpec(TAG_BITS, iv))
            val plain = cipher.doFinal(sealed)
            try {
                String(plain, Charsets.UTF_8)
            } finally {
                plain.fill(0)
            }
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: IllegalArgumentException) {
            null
        }
    }

    fun clear() {
        try {
            Files.deleteIfExists(file.toPath())
        } catch (error: IOException) {
            throw IllegalStateException("could not remove the saved key", error)
        }
        keys.delete()
    }

    fun has(): Boolean = load() != null

    private fun readBounded(): ByteArray? {
        if (!file.isFile) return null
        if (file.length() > MAX_BLOB_BYTES) return null
        val buffer = ByteArray(MAX_BLOB_BYTES + 1)
        val total = try {
            file.inputStream().use { input ->
                var read = 0
                while (read < buffer.size) {
                    val count = input.read(buffer, read, buffer.size - read)
                    if (count < 0) break
                    read += count
                }
                read
            }
        } catch (_: FileNotFoundException) {
            return null
        }
        return if (total <= MAX_BLOB_BYTES) buffer.copyOf(total) else null
    }

    private fun writeAtomically(blob: ByteArray) {
        val parent = file.parentFile ?: throw IOException("key file has no directory")
        if (!parent.exists() && !parent.mkdirs()) throw IOException("could not create the key directory")
        val temp = File(parent, ".tmp-$BLOB_NAME")
        try {
            Files.deleteIfExists(temp.toPath())
            FileOutputStream(temp).use { output ->
                output.write(blob)
                output.fd.sync()
            }
            try {
                Files.move(
                    temp.toPath(),
                    file.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                // Same-directory move on Android/Linux is atomic; keep a fallback for other filesystems.
                Files.move(temp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING)
            }
        } finally {
            Files.deleteIfExists(temp.toPath())
        }
    }
}
