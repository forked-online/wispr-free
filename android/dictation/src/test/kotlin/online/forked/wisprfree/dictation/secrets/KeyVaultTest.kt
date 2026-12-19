package online.forked.wisprfree.dictation.secrets

import java.io.File
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class KeyVaultTest {
    @get:Rule val folder = TemporaryFolder()

    private class FakeKeys : VaultKeySource {
        var current: SecretKey = generate()
        var deletes = 0

        override fun key(): SecretKey = current

        override fun delete() {
            deletes += 1
            current = generate()
        }

        private fun generate(): SecretKey =
            KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    }

    private fun file() = File(folder.root, "ai-key.bin")

    @Test fun savesLoadsAndClearsWithoutStoringThePlainKey() {
        val keys = FakeKeys()
        val file = file()
        val vault = KeyVault(file, keys)
        val secret = "sk-or-test-0000000000"

        assertFalse(vault.has())
        assertNull(vault.load())

        vault.save(secret)
        assertTrue(vault.has())
        assertEquals(secret, vault.load())
        assertTrue(file.isFile)

        val bytes = file.readBytes()
        assertFalse(String(bytes, Charsets.ISO_8859_1).contains(secret))
        assertEquals(1.toByte(), bytes[0])
        assertTrue(bytes.size >= 1 + 12 + 16)

        vault.clear()
        assertFalse(vault.has())
        assertNull(vault.load())
        assertFalse(file.exists())
        assertEquals(1, keys.deletes)
    }

    @Test fun eachSaveUsesAFreshIvAndReplacesTheBlob() {
        val vault = KeyVault(file(), FakeKeys())
        vault.save("first secret")
        val first = file().readBytes()
        vault.save("second secret")
        val second = file().readBytes()

        assertFalse(first.contentEquals(second))
        assertFalse(first.copyOfRange(1, 13).contentEquals(second.copyOfRange(1, 13)))
        assertEquals("second secret", vault.load())
        assertEquals(listOf("ai-key.bin"), folder.root.list()!!.toList())
    }

    @Test fun loadReturnsNullForBrokenOrOversizedFiles() {
        val file = file()
        val vault = KeyVault(file, FakeKeys())
        vault.save("secret")
        val valid = file.readBytes()

        val tampered = valid.clone()
        tampered[tampered.lastIndex] = (tampered[tampered.lastIndex].toInt() xor 1).toByte()
        file.writeBytes(tampered)
        assertNull(vault.load())
        assertFalse(vault.has())

        file.writeBytes(valid.copyOf(valid.size - 1))
        assertNull(vault.load())

        val wrongVersion = valid.clone()
        wrongVersion[0] = 2.toByte()
        file.writeBytes(wrongVersion)
        assertNull(vault.load())

        file.writeBytes(ByteArray(0))
        assertNull(vault.load())
        file.writeBytes(ByteArray(5000) { 1 })
        assertNull(vault.load())
        file.writeBytes(valid)
        assertEquals("secret", vault.load())
    }

    @Test fun aDifferentKeystoreKeyCannotDecryptTheBlob() {
        val file = file()
        KeyVault(file, FakeKeys()).save("secret")
        val other = KeyVault(file, FakeKeys())
        assertNull(other.load())
        assertFalse(other.has())
    }

    @Test fun rejectsBlankAndOversizedKeysWithoutReplacingTheSavedOne() {
        val file = file()
        val vault = KeyVault(file, FakeKeys())
        vault.save("valid")
        val before = file.readBytes()

        assertThrows(IllegalArgumentException::class.java) { vault.save("   ") }
        assertThrows(IllegalArgumentException::class.java) { vault.save("x".repeat(4097)) }
        assertArrayEquals(before, file.readBytes())
        assertEquals("valid", vault.load())

        vault.save("a".repeat(4096))
        assertEquals(4096, vault.load()!!.length)

        val emoji = "😀"
        vault.save(emoji.repeat(1024))
        assertEquals(emoji.repeat(1024), vault.load())
        assertThrows(IllegalArgumentException::class.java) { vault.save(emoji.repeat(1025)) }
    }

    @Test fun createsTheDirectoryAndClearsAnEmptyVault() {
        val file = File(File(folder.root, "nested"), "ai-key.bin")
        val keys = FakeKeys()
        val vault = KeyVault(file, keys)
        vault.save("secret")
        assertEquals("secret", vault.load())
        vault.clear()
        vault.clear()
        assertFalse(file.exists())
        assertEquals(2, keys.deletes)
    }
}
