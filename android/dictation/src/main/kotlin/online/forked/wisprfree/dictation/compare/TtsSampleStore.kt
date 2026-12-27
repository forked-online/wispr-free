package online.forked.wisprfree.dictation.compare

import online.forked.wisprfree.dictation.tts.AudioFocus
import online.forked.wisprfree.dictation.tts.SpeechPlayer

enum class TtsPlayback {
    /** To the end, or until it was stopped. */
    HEARD,

    /** The samples were wiped since. */
    GONE,

    /** The output failed or another app has it; the sample is still here. */
    FAILED,
}

/** What the voices of the last comparison said, in memory only, and the one that plays. */
class TtsSampleStore(
    private val player: SpeechPlayer,
    private val focus: AudioFocus,
    /** The app is not in front, so nothing may be kept. */
    private val isPaused: () -> Boolean,
) {
    private val samples = HashMap<String, TtsCompareOutcome.Measured>()

    /** Changes with every wipe, so that a run started before it can't bring samples back. */
    private var run = 0L
    private var playback = 0L
    private var whenDone: ((TtsPlayback) -> Unit)? = null

    /**
     * Makes room for a new run. Only [keep] with the number returned here adds samples. A run that
     * begins while paused keeps none, also after the app is back: the pause that wipes came before it.
     */
    @Synchronized fun begin(): Long {
        stop()
        return if (isPaused()) KEEPS_NONE else run
    }

    /** False once a newer run began or [stop] was called, and while paused. */
    @Synchronized fun wants(run: Long) = run == this.run && !isPaused()

    /** Takes over [sample], or wipes it when [run] is no longer wanted. */
    @Synchronized fun keep(run: Long, id: String, sample: TtsCompareOutcome.Measured) {
        if (wants(run)) samples.put(id, sample)?.close() else sample.close()
    }

    /** The voices of [run] whose samples are here. */
    @Synchronized fun playable(run: Long): Set<String> = if (wants(run)) samples.keys.toSet() else emptySet()

    @Synchronized fun play(id: String, done: (TtsPlayback) -> Unit) {
        silence()
        val sample = samples[id] ?: return done(TtsPlayback.GONE)
        if (!focus.request()) return done(TtsPlayback.FAILED)
        val mine = ++playback
        whenDone = done
        // The player wipes what it gets.
        player.play(sample.pcm16.copyOf(), sample.sampleRate) { heard ->
            played(mine, if (heard) TtsPlayback.HEARD else TtsPlayback.FAILED)
        }
    }

    /** Stops the sample that plays; it can be played again. */
    @Synchronized fun silence() {
        if (whenDone != null) finish(TtsPlayback.HEARD)
    }

    /** Goes silent and wipes the samples. A run in progress adds none any more. */
    @Synchronized fun stop() {
        run++
        silence()
        samples.values.forEach { it.close() }
        samples.clear()
    }

    @Synchronized private fun played(mine: Long, result: TtsPlayback) {
        if (mine == playback) finish(result)
    }

    private fun finish(result: TtsPlayback) {
        playback++
        val done = whenDone
        whenDone = null
        player.stop() // also frees the output after the last of it was heard
        focus.abandon()
        done?.invoke(result)
    }

    private companion object {
        /** The number of no run: they count up from 0. */
        const val KEEPS_NONE = -1L
    }
}
