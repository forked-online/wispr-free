package online.forked.wisprfree.dictation.engine

import android.content.Context
import java.io.File
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.Engine
import online.forked.wisprfree.core.activeModel

interface SpeechEngine : AutoCloseable {
    val modelId: String
    fun transcribe(pcm16: ByteArray): String
}

class RustSpeechEngine(private val engine: Engine) : SpeechEngine {
    override val modelId = engine.modelId()
    override fun transcribe(pcm16: ByteArray) = engine.transcribePcm16(pcm16)
    override fun close() = engine.close()
}

/** Shared with the app's UI process: Tauri's `app_data_dir()` is `dataDir` on Android. */
fun modelsRoot(context: Context) = File(context.dataDir, "speech")

/** Where [EngineHolder] gets its model. Debug and release builds each have their own `engineSource`. */
class EngineSource(val activeModel: () -> String?, val load: () -> SpeechEngine)

fun realEngine(context: Context): EngineSource {
    val root = modelsRoot(context).path
    return EngineSource({ activeModel(root) }, { RustSpeechEngine(Engine.load(root)) })
}

sealed interface TranscriptionResult {
    data class Text(val text: String) : TranscriptionResult {
        override fun toString() = "Text(length=${text.length})" // never print what was said
    }
    data object NothingHeard : TranscriptionResult
    data object NoModel : TranscriptionResult
    data class Failed(val error: Throwable) : TranscriptionResult {
        override fun toString() = "Failed(${error.javaClass.simpleName})"
    }
}

/**
 * Keeps the active model loaded between dictations. One worker thread does all loading,
 * transcribing and closing, so only that thread touches [engine]. Results arrive on [callbacks].
 */
class EngineHolder(
    private val activeModel: () -> String?,
    private val load: () -> SpeechEngine,
    private val callbacks: Executor,
    private val log: (String) -> Unit = {},
) {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "wispr-engine") }
    private var engine: SpeechEngine? = null
    @Volatile private var stopped = false

    /** Only checks files, so the main thread can call it. */
    fun hasActiveModel() = activeModel() != null

    /** Loads the model while the user is still speaking. [transcribe] reports any failure. */
    fun warmUp() = enqueue {
        activeModel()?.let(::engineFor)
    }

    /** [audio] runs on the worker thread and may wait for the recording to end. Null is a failure. */
    fun transcribe(audio: () -> ByteArray?, done: (TranscriptionResult) -> Unit) = enqueue {
        val result = transcribeNow(audio)
        log("transcribe result=$result")
        callbacks.execute { if (!stopped) done(result) }
    }

    /** Frees the model after the work in progress; the next dictation loads it again. */
    fun trimMemory() = enqueue(::closeEngine)

    /** Drops results that were not delivered yet and frees the model. */
    fun shutdown() {
        stopped = true
        enqueue(::closeEngine)
        worker.shutdown()
    }

    private fun transcribeNow(audio: () -> ByteArray?): TranscriptionResult {
        var bytes: ByteArray? = null
        return try {
            // Taken first, so that it is wiped below even when the model can't be loaded.
            bytes = audio()
            val model = activeModel()
            when {
                stopped || bytes == null -> TranscriptionResult.Failed(IllegalStateException("no audio"))
                model == null -> TranscriptionResult.NoModel
                else -> {
                    val current = engineFor(model)
                    TranscriptionResult.Text(timed("transcribe") { current.transcribe(bytes) })
                }
            }
        } catch (_: BindException.NoSpeech) {
            TranscriptionResult.NothingHeard
        } catch (_: BindException.NoActiveModel) {
            TranscriptionResult.NoModel
        } catch (_: BindException.ModelNotInstalled) {
            TranscriptionResult.NoModel
        } catch (error: Exception) {
            TranscriptionResult.Failed(error)
        } finally {
            bytes?.fill(0)
        }
    }

    private fun engineFor(model: String): SpeechEngine {
        engine?.let { if (it.modelId == model) return it }
        closeEngine() // before loading, so two models are never in memory together
        return timed("load model=$model", load).also { engine = it }
    }

    private fun closeEngine() {
        val old = engine ?: return
        engine = null
        old.close()
    }

    /** An exception that escapes the worker would crash the service, so it ends here. */
    private fun enqueue(task: () -> Unit) {
        try {
            worker.execute {
                try {
                    task()
                } catch (error: Exception) {
                    log("engine error=${error.javaClass.simpleName}")
                }
            }
        } catch (_: RejectedExecutionException) {
            log("engine is shut down")
        }
    }

    private fun <T> timed(what: String, action: () -> T): T {
        val start = System.nanoTime()
        return action().also { log("$what ms=${(System.nanoTime() - start) / 1_000_000}") }
    }
}
