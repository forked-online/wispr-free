package online.forked.wisprfree.dictation.tts

import android.content.Context
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.TtsEngine
import online.forked.wisprfree.core.activeTtsModel
import online.forked.wisprfree.dictation.engine.EngineHolder.DelayScheduler
import online.forked.wisprfree.dictation.engine.EngineHolder.ScheduledTask
import online.forked.wisprfree.dictation.engine.ExecutorDelayScheduler
import online.forked.wisprfree.dictation.engine.modelsRoot

interface SpeechSynthesizer : AutoCloseable {
    val modelId: String
    val sampleRate: Int
    val numSpeakers: Int

    /** One sentence as little-endian mono PCM16. */
    fun synthesizePcm16(text: String, speed: Float, sid: Int): ByteArray
}

class RustSpeechSynthesizer(private val engine: TtsEngine) : SpeechSynthesizer {
    override val modelId = engine.modelId()
    override val sampleRate = engine.sampleRate().toInt()
    override val numSpeakers = engine.numSpeakers().toInt()
    override fun synthesizePcm16(text: String, speed: Float, sid: Int) =
        engine.synthesizeSentencePcm16(text, speed, sid)
    override fun close() = engine.close()
}

/** Where [TtsEngineHolder] gets its voice. */
class TtsSource(val activeModel: () -> String?, val load: (modelId: String) -> SpeechSynthesizer)

fun ttsSource(context: Context): TtsSource {
    val root = modelsRoot(context).path
    return TtsSource({ activeTtsModel(root) }, { RustSpeechSynthesizer(TtsEngine.loadModel(root, it)) })
}

sealed interface SynthesisResult {
    class Audio(val pcm16: ByteArray, val sampleRate: Int, val modelId: String, val numSpeakers: Int) : SynthesisResult {
        override fun toString() = "Audio(bytes=${pcm16.size})"
    }
    data object NoModel : SynthesisResult
    data class Failed(val error: Throwable) : SynthesisResult {
        override fun toString() = "Failed(${error.javaClass.simpleName})"
    }
}

/**
 * Keeps the active voice loaded while reading. Like `EngineHolder`, one worker thread does all
 * loading, synthesizing and closing, so only that thread touches [voice]. Unlike there, the idle
 * timeout starts only at [releaseAfterUse]: one sentence can play for longer than the timeout.
 */
class TtsEngineHolder(
    private val source: TtsSource,
    private val callbacks: Executor,
    /** Called on [callbacks] after the idle timeout freed the voice. */
    private val onReleased: () -> Unit = {},
    private val log: (String) -> Unit = {},
    private val delayScheduler: DelayScheduler = ExecutorDelayScheduler("wispr-tts-release"),
) {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "wispr-tts-engine") }
    private var voice: SpeechSynthesizer? = null
    private var releaseTask: ScheduledTask? = null
    private var releaseGeneration = 0L
    @Volatile private var stopped = false

    /**
     * Synthesizes one sentence with the voice that is active by then. [speaker] gives the speaker
     * for a voice's id. [model] names another downloaded voice to use instead. Does nothing when
     * [wanted] is false by the time the worker gets to it.
     */
    fun synthesize(
        text: String,
        speed: Float,
        speaker: (String) -> Int,
        wanted: () -> Boolean,
        model: String? = null,
        done: (SynthesisResult) -> Unit,
    ) = enqueue {
        if (!wanted() || stopped) return@enqueue
        cancelScheduledRelease()
        val result = synthesizeNow(text, speed, speaker, model)
        log("synthesize result=$result")
        callbacks.execute { if (!stopped) done(result) }
    }

    /** Frees the voice in ten seconds, unless another sentence comes first. */
    fun releaseAfterUse() = enqueue {
        cancelScheduledRelease()
        val generation = releaseGeneration
        releaseTask = delayScheduler.schedule(RELEASE_DELAY_MILLIS) {
            enqueue {
                if (generation == releaseGeneration) {
                    releaseTask = null
                    try {
                        closeVoice()
                    } finally {
                        callbacks.execute { if (!stopped) onReleased() }
                    }
                }
            }
        }
    }

    /** Frees the voice after the work in progress; the next sentence loads it again. */
    fun trimMemory() = enqueue(::closeVoice)

    /** Drops results that were not delivered yet and frees the voice. */
    fun shutdown() {
        stopped = true
        delayScheduler.shutdown()
        enqueue(::closeVoice)
        worker.shutdown()
    }

    private fun synthesizeNow(
        text: String,
        speed: Float,
        speaker: (String) -> Int,
        named: String?,
    ): SynthesisResult = try {
        val model = named ?: source.activeModel()
        if (model == null) {
            closeVoice()
            SynthesisResult.NoModel
        } else {
            val current = voiceFor(model)
            val pcm = timed("synthesize") {
                current.synthesizePcm16(text, speed, speaker(current.modelId))
            }
            SynthesisResult.Audio(pcm, current.sampleRate, current.modelId, current.numSpeakers)
        }
    } catch (_: BindException.NoActiveModel) {
        SynthesisResult.NoModel
    } catch (_: BindException.ModelNotInstalled) {
        SynthesisResult.NoModel
    } catch (error: Exception) {
        SynthesisResult.Failed(error)
    }

    private fun voiceFor(model: String): SpeechSynthesizer {
        voice?.let { if (it.modelId == model) return it }
        closeVoice() // before loading, so two voices are never in memory together
        return timed("load voice=$model") { source.load(model) }.also { voice = it }
    }

    private fun closeVoice() {
        val old = voice ?: return
        voice = null
        old.close()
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
                    log("tts engine error=${error.javaClass.simpleName}")
                }
            }
        } catch (_: RejectedExecutionException) {
            log("tts engine is shut down")
        }
    }

    private fun <T> timed(what: String, action: () -> T): T {
        val start = System.nanoTime()
        return action().also { log("$what ms=${(System.nanoTime() - start) / 1_000_000}") }
    }

    private companion object {
        const val RELEASE_DELAY_MILLIS = 10_000L
    }
}
