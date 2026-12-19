package online.forked.wisprfree.dictation.compare

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.Process
import android.os.RemoteException
import android.os.SharedMemory
import android.system.OsConstants
import android.util.Log
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.Engine
import online.forked.wisprfree.dictation.engine.modelsRoot

private const val TAG = "WisprCompare"
private const val MSG_RUN = 1
private const val MSG_MEASURED = 2
private const val MSG_FAILED = 3
/** First reply, before loading: arg1 is the helper's pid, so the app can end a stuck helper. */
private const val MSG_STARTED = 4
private const val KEY_PCM = "pcm"
private const val KEY_LENGTH = "length"
private const val KEY_MODEL = "model"
private const val KEY_TEXT = "text"
private const val KEY_LOAD_MS = "loadMs"
private const val KEY_TRANSCRIBE_MS = "transcribeMs"
private const val KEY_PEAK_BYTES = "peakBytes"

/** Load and transcribe; a model that takes longer counts as failed. */
private const val MODEL_TIMEOUT_SECONDS = 180L

/** How long to wait for the old helper process to be gone before the next model starts. */
private const val EXIT_TIMEOUT_SECONDS = 5L

/**
 * Runs in its own process (`:compare`), one model per process: it loads the model, transcribes
 * the audio, reads its own peak memory, answers and ends the process. A crash fails only that model.
 */
class CompareService : Service() {
    private val worker = HandlerThread("wispr-compare")
    private lateinit var messenger: Messenger

    override fun onCreate() {
        super.onCreate()
        worker.start()
        messenger = Messenger(Handler(worker.looper) { message -> handle(message); true })
    }

    override fun onBind(intent: Intent): IBinder = messenger.binder

    private fun handle(message: Message) {
        if (message.what != MSG_RUN) return
        val replyTo = message.replyTo
        val shared = message.data.getParcelable(KEY_PCM, SharedMemory::class.java)
        val length = message.data.getInt(KEY_LENGTH, -1)
        val model = message.data.getString(KEY_MODEL)
        reply(replyTo, Message.obtain(null, MSG_STARTED, Process.myPid(), 0))
        var pcm: ByteArray? = null
        val answer = try {
            if (shared == null || model == null || length !in 0..shared.size) error("missing audio or model")
            pcm = readOnlyCopy(shared, length)
            measure(pcm, model)
        } catch (error: Exception) {
            Log.w(TAG, "compare model=$model error=${error.javaClass.simpleName}")
            Message.obtain(null, MSG_FAILED)
        } finally {
            pcm?.fill(0)
            shared?.close()
        }
        reply(replyTo, answer)
        // The next model gets a fresh process, so its peak memory is its own.
        stopSelf()
        Process.killProcess(Process.myPid())
    }

    /** The engine takes an array; the mapping is read-only and gone before transcription. */
    private fun readOnlyCopy(shared: SharedMemory, length: Int): ByteArray {
        val mapping = shared.mapReadOnly()
        try {
            return ByteArray(length).also { mapping.get(it) }
        } finally {
            SharedMemory.unmap(mapping)
        }
    }

    private fun reply(replyTo: Messenger?, message: Message) {
        try {
            replyTo?.send(message)
        } catch (error: RemoteException) {
            Log.w(TAG, "compare reply error=${error.javaClass.simpleName}")
        }
    }

    private fun measure(pcm: ByteArray, model: String): Message {
        val start = System.nanoTime()
        val engine = Engine.loadModel(modelsRoot(this).path, model)
        val loaded = System.nanoTime()
        val text = try {
            engine.transcribePcm16(pcm)
        } catch (_: BindException.NoSpeech) {
            "" // timed all the same; the row says nothing was heard
        } finally {
            engine.close()
        }
        val done = System.nanoTime()
        return Message.obtain(null, MSG_MEASURED).apply {
            data = Bundle().apply {
                putString(KEY_TEXT, text)
                putLong(KEY_LOAD_MS, (loaded - start) / 1_000_000)
                putLong(KEY_TRANSCRIBE_MS, (done - loaded) / 1_000_000)
                peakBytes(File("/proc/self/status").readText())?.let { putLong(KEY_PEAK_BYTES, it) }
            }
        }
    }
}

/**
 * The recording in shared memory: written once by the app, mapped read-only by each helper.
 * [close] zeroes the app's own mapping, unmaps it and releases the memory.
 */
class AndroidSharedPcm(pcm: ByteArray) : SharedPcm {
    val memory: SharedMemory = SharedMemory.create("wispr-compare", pcm.size)
    val length = pcm.size
    private val mapping: ByteBuffer

    init {
        try {
            mapping = memory.mapReadWrite()
        } catch (error: Exception) {
            memory.close()
            throw error
        }
        mapping.put(pcm)
        // Helpers can only map it read-only; this mapping stays writable for the wipe in close().
        memory.setProtect(OsConstants.PROT_READ)
    }

    override fun close() {
        for (i in 0 until length) mapping.put(i, 0)
        SharedMemory.unmap(mapping)
        memory.close()
    }
}

/**
 * The app's side: binds a fresh [CompareService] for each model and blocks until it answers, dies,
 * times out or is cancelled. A helper that hasn't answered is killed by its pid, and the next model
 * starts only after the old process is gone. Call it from a worker thread; replies arrive on the
 * main looper.
 */
class ServiceModelRunner(private val context: Context) : (SharedPcm, String) -> CompareOutcome {
    private val current = AtomicReference<CompletableFuture<CompareOutcome>?>(null)

    /** Stops the model in progress; its row reads as skipped. */
    fun cancel() {
        current.get()?.complete(CompareOutcome.Skipped)
    }

    override fun invoke(audio: SharedPcm, modelId: String): CompareOutcome {
        val shared = audio as AndroidSharedPcm
        val result = CompletableFuture<CompareOutcome>()
        val answered = AtomicBoolean(false)
        val pid = AtomicInteger(0)
        val gone = CountDownLatch(1)
        val service = AtomicReference<IBinder?>(null) // held so the death link below stays alive
        val replies = Messenger(Handler(Looper.getMainLooper()) { message ->
            if (message.what == MSG_STARTED) {
                pid.set(message.arg1)
            } else {
                answered.set(true)
                result.complete(outcome(message))
            }
            true
        })
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                service.set(binder)
                try {
                    binder.linkToDeath({
                        gone.countDown()
                        result.complete(CompareOutcome.Failed)
                    }, 0)
                    Messenger(binder).send(Message.obtain(null, MSG_RUN).apply {
                        replyTo = replies
                        data = Bundle().apply {
                            putParcelable(KEY_PCM, shared.memory)
                            putInt(KEY_LENGTH, shared.length)
                            putString(KEY_MODEL, modelId)
                        }
                    })
                } catch (error: RemoteException) {
                    Log.w(TAG, "compare send error=${error.javaClass.simpleName}")
                    gone.countDown()
                    result.complete(CompareOutcome.Failed)
                }
            }

            override fun onServiceDisconnected(name: ComponentName) {
                result.complete(CompareOutcome.Failed)
            }

            override fun onBindingDied(name: ComponentName) {
                gone.countDown()
                result.complete(CompareOutcome.Failed)
            }

            override fun onNullBinding(name: ComponentName) {
                gone.countDown()
                result.complete(CompareOutcome.Failed)
            }
        }
        current.set(result)
        if (!context.bindService(Intent(context, CompareService::class.java), connection, Context.BIND_AUTO_CREATE)) {
            current.set(null)
            context.unbindService(connection)
            return CompareOutcome.Failed
        }
        return try {
            result.get(MODEL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (_: TimeoutException) {
            Log.w(TAG, "compare model=$modelId timed out")
            CompareOutcome.Failed
        } finally {
            current.set(null)
            // Timed out or cancelled: end the helper now rather than when it finishes.
            val helper = pid.get()
            if (!answered.get() && helper > 0) Process.killProcess(helper)
            context.unbindService(connection)
            // Binding again before the old process is gone could reach the dying process.
            if (service.get() != null && !gone.await(EXIT_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
                Log.w(TAG, "compare helper still running")
            }
            service.set(null)
        }
    }

    private fun outcome(message: Message): CompareOutcome {
        if (message.what != MSG_MEASURED) return CompareOutcome.Failed
        val data = message.data
        return CompareOutcome.Measured(
            text = data.getString(KEY_TEXT) ?: "",
            loadMs = data.getLong(KEY_LOAD_MS),
            transcribeMs = data.getLong(KEY_TRANSCRIBE_MS),
            peakBytes = if (data.containsKey(KEY_PEAK_BYTES)) data.getLong(KEY_PEAK_BYTES) else null,
        )
    }
}
