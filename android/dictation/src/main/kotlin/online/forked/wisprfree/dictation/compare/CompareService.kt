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
import android.util.Log
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicReference
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.Engine
import online.forked.wisprfree.dictation.engine.modelsRoot

private const val TAG = "WisprCompare"
private const val MSG_RUN = 1
private const val MSG_MEASURED = 2
private const val MSG_FAILED = 3
private const val KEY_PCM = "pcm"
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
        val pcm = message.data.getByteArray(KEY_PCM)
        val model = message.data.getString(KEY_MODEL)
        val answer = try {
            if (pcm == null || model == null) error("missing audio or model")
            measure(pcm, model)
        } catch (error: Exception) {
            Log.w(TAG, "compare model=$model error=${error.javaClass.simpleName}")
            Message.obtain(null, MSG_FAILED)
        } finally {
            pcm?.fill(0)
        }
        try {
            replyTo?.send(answer)
        } catch (error: RemoteException) {
            Log.w(TAG, "compare reply error=${error.javaClass.simpleName}")
        }
        // The next model gets a fresh process, so its peak memory is its own.
        stopSelf()
        Process.killProcess(Process.myPid())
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
 * The app's side: binds a fresh [CompareService] for each model and blocks until it answers or
 * dies. Call it from a worker thread; replies arrive on the main looper.
 */
class ServiceModelRunner(private val context: Context) : (ByteArray, String) -> CompareOutcome {
    override fun invoke(pcm: ByteArray, modelId: String): CompareOutcome {
        val result = CompletableFuture<CompareOutcome>()
        val gone = CountDownLatch(1)
        val service = AtomicReference<IBinder?>(null) // held so the death link below stays alive
        val replies = Messenger(Handler(Looper.getMainLooper()) { message ->
            result.complete(outcome(message))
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
                            putByteArray(KEY_PCM, pcm)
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
        if (!context.bindService(Intent(context, CompareService::class.java), connection, Context.BIND_AUTO_CREATE)) {
            context.unbindService(connection)
            return CompareOutcome.Failed
        }
        return try {
            result.get(MODEL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (_: TimeoutException) {
            Log.w(TAG, "compare model=$modelId timed out")
            CompareOutcome.Failed
        } finally {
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
