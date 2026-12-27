package online.forked.wisprfree.dictation.engine

import android.content.Context
import java.io.File
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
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
    private val delayScheduler: DelayScheduler = ExecutorDelayScheduler("wispr-engine-release"),
) {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "wispr-engine") }
    private var engine: SpeechEngine? = null
    private var releaseTask: ScheduledTask? = null
    private var releaseGeneration = 0L
    @Volatile private var stopped = false

    /** Only checks files, so the main thread can call it. */
    fun hasActiveModel(): Boolean {
        val model = activeModel()
        if (model == null) enqueue(::closeEngine)
        return model != null
    }

    /** Loads the model while the user is still speaking. [transcribe] reports any failure. */
    fun warmUp() = enqueue {
        cancelScheduledRelease()
        val model = activeModel()
        if (model == null) closeEngine() else engineFor(model)
    }

    /** [audio] runs on the worker thread and may wait for the recording to end. Null is a failure. */
    fun transcribe(audio: () -> ByteArray?, done: (TranscriptionResult) -> Unit) = enqueue {
        cancelScheduledRelease()
        val result = transcribeNow(audio)
        scheduleRelease()
        log("transcribe result=$result")
        callbacks.execute { if (!stopped) done(result) }
    }

    /** Starts the idle timeout when a recording ends without transcription. */
    fun releaseAfterUse() = enqueue(::scheduleRelease)

    /** Frees the model after the work in progress; the next dictation loads it again. */
    fun trimMemory() = enqueue(::closeEngine)

    /** Drops results that were not delivered yet and frees the model. */
    fun shutdown() {
        stopped = true
        delayScheduler.shutdown()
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
                model == null -> {
                    closeEngine()
                    TranscriptionResult.NoModel
                }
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

    private fun scheduleRelease() {
        cancelScheduledRelease()
        val generation = releaseGeneration
        releaseTask = delayScheduler.schedule(RELEASE_DELAY_MILLIS) {
            enqueue {
                if (generation == releaseGeneration) {
                    releaseTask = null
                    closeEngine()
                }
            }
        }
    }

    private fun cancelScheduledRelease() {
        releaseGeneration++
        releaseTask?.cancel()
        releaseTask = null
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

    fun interface ScheduledTask {
        fun cancel()
    }

    interface DelayScheduler {
        fun schedule(delayMillis: Long, task: () -> Unit): ScheduledTask
        fun shutdown() = Unit
    }

    private companion object {
        const val RELEASE_DELAY_MILLIS = 10_000L
    }
}

class ExecutorDelayScheduler(threadName: String) : EngineHolder.DelayScheduler {
    private val executor: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor {
        Thread(it, threadName)
    }

    override fun schedule(delayMillis: Long, task: () -> Unit): EngineHolder.ScheduledTask {
        val future: ScheduledFuture<*> = executor.schedule(task, delayMillis, TimeUnit.MILLISECONDS)
        return EngineHolder.ScheduledTask { future.cancel(false) }
    }

    override fun shutdown() { executor.shutdownNow() }
}
