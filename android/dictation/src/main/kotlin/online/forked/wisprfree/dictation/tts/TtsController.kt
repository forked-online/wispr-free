package online.forked.wisprfree.dictation.tts

import android.media.AudioManager
import java.util.Locale
import online.forked.wisprfree.core.SpeakerChoice
import online.forked.wisprfree.core.TtsSettings
import online.forked.wisprfree.core.TtsSettingsPatch

sealed interface TtsState {
    data object Idle : TtsState
    data object NoModel : TtsState
    data class Loading(val modelName: String) : TtsState
    data class Speaking(
        val modelId: String,
        val modelName: String,
        /** From 0. */
        val sentenceIndex: Int,
        val sentenceCount: Int,
        /** Waiting texts, without the one being read. */
        val queueSize: Int,
        val speed: Float,
        val speakerId: Int,
        /** 1 until the voice has loaded. */
        val numSpeakers: Int,
        val cleanMarkdown: Boolean,
    ) : TtsState
    /** [resumesByItself]: a call or another short sound paused it, not the user. */
    data class Paused(val at: Speaking, val resumesByItself: Boolean = false) : TtsState
    data class Error(val reason: TtsProblem) : TtsState
}

/** True while there is a text to read, also when paused. */
val TtsState.isActive get() = this is TtsState.Loading || this is TtsState.Speaking || this is TtsState.Paused

/** True while a text is read or about to be, not while it is paused. */
val TtsState.isReading get() = this is TtsState.Loading || this is TtsState.Speaking

/**
 * Whether unplugged earbuds matter: sound is playing, or will start again without the user. The
 * second case is a call during which the earbuds go away.
 */
val TtsState.needsNoiseWarning
    get() = isReading || (this is TtsState.Paused && resumesByItself)

enum class TtsProblem { VOICE_FAILED, AUDIO_FAILED, START_FAILED }

private val SPEEDS = listOf(1f, 1.25f, 1.5f, 1.75f, 2f)

/** The speed after [speed] on the speed chip; back to 1 after the last. */
fun nextSpeed(speed: Float) = SPEEDS.firstOrNull { it > speed } ?: SPEEDS.first()

/** "1.0", "1.25". */
fun speedText(speed: Float): String = String.format(Locale.ROOT, "%.2f", speed).removeSuffix("0")

sealed interface EnqueueResult {
    /** [size] texts now wait; 0 when nothing was being read and this one starts at once. */
    data class Enqueued(val size: Int) : EnqueueResult
    data object QueueFull : EnqueueResult
    data object Empty : EnqueueResult
}

data class Voice(val id: String, val name: String)

/** Plays one sentence at a time. Reports come on the controller's thread. */
interface SpeechPlayer {
    /** [done] gets true once the sentence was heard, false when the output failed; nothing after [stop]. */
    fun play(pcm16: ByteArray, sampleRate: Int, done: (Boolean) -> Unit)
    fun pause()
    fun resume()

    /** Silent at once; what was not heard yet is dropped. */
    fun stop()
    fun duck(on: Boolean)
    fun shutdown()
}

interface AudioFocus {
    /** False when Android refuses, as during a phone call. */
    fun request(): Boolean
    fun abandon()
}

interface TtsPlatform {
    /** The sentences to read; empty when there is nothing to speak. */
    fun prepare(text: String, cleanMarkdown: Boolean): List<String>
    fun activeVoice(): Voice?
    fun loadSettings(): TtsSettings

    /** Saves only what [patch] names: the app and the hold menu change the others. */
    fun updateSettings(patch: TtsSettingsPatch)
    fun render(state: TtsState)
    fun log(line: String)
}

/**
 * Reads texts aloud, sentence by sentence. While one sentence plays, the next one is synthesized,
 * so there is no gap between them. All calls and callbacks belong on one thread (the main thread).
 * Never logs what is read.
 */
class TtsController(
    private val engine: TtsEngineHolder,
    private val player: SpeechPlayer,
    private val focus: AudioFocus,
    private val platform: TtsPlatform,
) {
    var state: TtsState = TtsState.Idle
        private set

    private val queue = TtsQueue()
    private var settings = platform.loadSettings()
    private var sentences = emptyList<String>()

    /** The sentence that plays, or that plays next when none does. */
    private var index = 0
    private var playing = false
    private var paused = false
    private var pausedByFocusLoss = false
    private var voice = Voice("", "")
    private var numSpeakers = 1
    private var loaded = false

    /** The sentence after the one that plays, synthesized ahead. */
    private var ready: SynthesisResult.Audio? = null
    private var synthesizing = false

    /** Changing one of these makes reports of older synthesis or playback count for nothing. */
    @Volatile private var synthesisId = 0L
    private var playbackId = 0L

    /** Reads [text] now, in place of the current one. False when there is nothing to speak. */
    fun speakNow(text: String): Boolean {
        val bounded = TtsQueue.bounded(text)
        if (isEmpty(bounded)) return false
        queue.replace(bounded)
        paused = false
        start(bounded)
        return true
    }

    /** Reads [text] after those already waiting; at once when nothing is being read. */
    fun enqueue(text: String): EnqueueResult {
        val bounded = TtsQueue.bounded(text)
        if (isEmpty(bounded)) return EnqueueResult.Empty
        if (!queue.enqueue(bounded)) return EnqueueResult.QueueFull
        if (queue.current == null) startNext() else show()
        return EnqueueResult.Enqueued(queue.size)
    }

    fun pause() {
        if (queue.current == null) return
        pausedByFocusLoss = false
        focus.abandon()
        hold()
    }

    fun resume() {
        if (queue.current == null || !paused || !takeFocus()) return
        letGo()
    }

    fun togglePlayPause() = if (paused) resume() else pause()

    /** Goes on with the next waiting text, or stops when there is none. */
    fun skipNext() {
        if (queue.current == null) return
        startNext()
    }

    fun skipSentence() {
        if (queue.current == null) return
        if (playing) {
            // What is ready or being synthesized is the next sentence already.
            stopPlayer()
        } else {
            dropAhead()
        }
        index++
        advance()
    }

    /** For a single "next" button, as on earbuds. */
    fun next() = if (queue.size > 0) skipNext() else skipSentence()

    fun stop() = end(TtsState.Idle)

    fun setSpeed(speed: Float) = change(TtsSettingsPatch(speed = speed))

    fun setSpeaker(sid: Int) {
        if (queue.current == null || sid !in 0 until numSpeakers) return
        change(TtsSettingsPatch(speaker = SpeakerChoice(voice.id, sid)))
    }

    /**
     * Prepares the current text again. ponytail: raw and cleaned sentences don't match one to one,
     * so it goes on at the same share of the text; map sentences to source offsets if that annoys.
     */
    fun setCleanMarkdown(enabled: Boolean) {
        if (enabled == settings.cleanMarkdown) return
        val text = queue.current
        if (text != null) {
            val before = sentences.size
            val next = if (playing) index + 1 else index
            sentences = platform.prepare(text, enabled)
            val moved = next * sentences.size / before
            index = if (playing) (moved - 1).coerceAtLeast(0) else moved
        }
        change(TtsSettingsPatch(cleanMarkdown = enabled))
    }

    /** [change] is one of `AudioManager.AUDIOFOCUS_…`. */
    fun onAudioFocusChange(change: Int) {
        if (queue.current == null) return
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> stop()
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> if (!paused) {
                pausedByFocusLoss = true
                hold()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> player.duck(true)
            AudioManager.AUDIOFOCUS_GAIN -> {
                player.duck(false)
                if (paused && pausedByFocusLoss) letGo()
            }
        }
    }

    /** Android would not let the service run. Says so, unless something is being read already. */
    fun startRefused() {
        if (queue.current == null) end(TtsState.Error(TtsProblem.START_FAILED))
    }

    /** The earbuds are gone: the phone's speaker must not go on reading, also not after a call. */
    fun onBecomingNoisy() = pause()

    fun trimMemory() = engine.trimMemory()

    fun shutdown() = cleanUp(platform::log, ::cut, queue::clear, focus::abandon, player::shutdown, engine::shutdown)

    override fun toString() = "TtsController(state=$state, $queue)"

    private fun isEmpty(text: String) = text.isBlank() || platform.prepare(text, settings.cleanMarkdown).isEmpty()

    private fun startNext() {
        while (true) {
            val text = queue.popNext() ?: return end(TtsState.Idle)
            if (start(text)) return
        }
    }

    /** False when [text] has nothing to speak (the Clean setting may have changed since it was added). */
    private fun start(text: String): Boolean {
        cut()
        settings = platform.loadSettings()
        sentences = platform.prepare(text, settings.cleanMarkdown)
        index = 0
        if (sentences.isEmpty()) return false
        val active = platform.activeVoice()
        if (active == null) {
            end(TtsState.NoModel)
            return true
        }
        if (active != voice) {
            voice = active
            numSpeakers = 1
            loaded = false
        }
        if (!paused && !takeFocus()) paused = true
        advance()
        return true
    }

    /** Plays what is ready and synthesizes one sentence ahead. */
    private fun advance() {
        if (index >= sentences.size) return startNext()
        if (!paused) {
            if (!playing) ready?.let(::play)
            val wanted = if (playing) index + 1 else index
            if (ready == null && !synthesizing && wanted < sentences.size) synthesize(sentences[wanted])
        }
        show()
    }

    private fun synthesize(sentence: String) {
        synthesizing = true
        val id = synthesisId
        val speakers = settings.speakers
        engine.synthesize(sentence, settings.speed, { speakers[it] ?: 0 }, { id == synthesisId }) { result ->
            if (id != synthesisId) {
                (result as? SynthesisResult.Audio)?.pcm16?.fill(0)
                return@synthesize
            }
            synthesizing = false
            when (result) {
                is SynthesisResult.Audio -> {
                    if (result.modelId != voice.id) {
                        voice = platform.activeVoice()?.takeIf { it.id == result.modelId }
                            ?: Voice(result.modelId, result.modelId)
                    }
                    numSpeakers = result.numSpeakers.coerceIn(1, MAX_SPEAKERS)
                    loaded = true
                    ready = result
                    advance()
                }
                SynthesisResult.NoModel -> end(TtsState.NoModel)
                is SynthesisResult.Failed -> end(TtsState.Error(TtsProblem.VOICE_FAILED))
            }
        }
    }

    private fun play(audio: SynthesisResult.Audio) {
        ready = null
        playing = true
        val id = ++playbackId
        player.play(audio.pcm16, audio.sampleRate) { heard ->
            if (id != playbackId) return@play
            playing = false
            if (heard) {
                index++
                advance()
            } else {
                end(TtsState.Error(TtsProblem.AUDIO_FAILED))
            }
        }
    }

    private fun hold() {
        paused = true
        player.pause()
        engine.releaseAfterUse()
        show()
    }

    private fun letGo() {
        paused = false
        pausedByFocusLoss = false
        player.resume()
        advance()
    }

    private fun takeFocus(): Boolean = focus.request().also { if (it) player.duck(false) }

    /** The text being read goes on with its own settings plus [patch], not with what others saved. */
    private fun change(patch: TtsSettingsPatch) {
        settings = TtsSettings(
            patch.speed ?: settings.speed,
            patch.cleanMarkdown ?: settings.cleanMarkdown,
            patch.speaker?.let { settings.speakers + (it.modelId to it.speaker) } ?: settings.speakers,
        )
        try {
            platform.updateSettings(patch)
        } catch (error: Exception) {
            platform.log("tts settings error=${error.javaClass.simpleName}")
        }
        if (queue.current == null) return
        dropAhead()
        advance()
    }

    private fun dropAhead() {
        synthesisId++
        synthesizing = false
        ready?.pcm16?.fill(0)
        ready = null
    }

    private fun cut() {
        dropAhead()
        stopPlayer()
    }

    private fun stopPlayer() {
        playbackId++
        playing = false
        player.stop()
    }

    private fun end(rest: TtsState) {
        cut()
        queue.clear()
        sentences = emptyList()
        index = 0
        paused = false
        pausedByFocusLoss = false
        loaded = false
        voice = Voice("", "")
        focus.abandon()
        engine.releaseAfterUse()
        show(rest)
    }

    private fun show() {
        val at = TtsState.Speaking(
            voice.id, voice.name, index, sentences.size, queue.size, settings.speed,
            (settings.speakers[voice.id] ?: 0).coerceIn(0, numSpeakers - 1), numSpeakers, settings.cleanMarkdown,
        )
        show(if (paused) TtsState.Paused(at, pausedByFocusLoss) else if (loaded) at else TtsState.Loading(voice.name))
    }

    private fun show(new: TtsState) {
        if (new == state) return
        state = new
        platform.render(new)
    }
}

/** Runs every step, also after one that throws. */
internal fun cleanUp(log: (String) -> Unit, vararg steps: () -> Unit) {
    for (step in steps) {
        try {
            step()
        } catch (error: Exception) {
            log("clean up error=${error.javaClass.simpleName}")
        }
    }
}
