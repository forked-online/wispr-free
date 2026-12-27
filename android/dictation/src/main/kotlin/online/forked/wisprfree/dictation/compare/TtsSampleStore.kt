package online.forked.wisprfree.dictation.compare

import online.forked.wisprfree.dictation.tts.AudioFocus
import online.forked.wisprfree.dictation.tts.SpeechPlayer

/** What the voices of the last comparison said, in memory only, and the one that plays. */
class TtsSampleStore(private val player: SpeechPlayer, private val focus: AudioFocus) {
    private val samples = HashMap<String, TtsCompareOutcome.Measured>()
    private var run = 0L
    private var playback = 0L
    private var whenHeard: ((Boolean) -> Unit)? = null

    /** Makes room for a new run. Only [keep] with the number returned here adds samples. */
    @Synchronized fun begin(): Long {
        wipe()
        return ++run
    }

    /** Takes over the samples in [rows], or wipes them when [run] is no longer wanted. */
    @Synchronized fun keep(run: Long, rows: List<TtsCompareRow>) {
        for ((id, outcome) in rows) {
            if (outcome !is TtsCompareOutcome.Measured) continue
            if (run == this.run) samples.put(id, outcome)?.close() else outcome.close()
        }
    }

    /** [done] gets false when there is nothing to play or the output fails, else true once heard or cut. */
    @Synchronized fun play(id: String, done: (Boolean) -> Unit) {
        silence()
        val sample = samples[id]
        if (sample == null || !focus.request()) return done(false)
        val mine = ++playback
        whenHeard = done
        // The player wipes what it gets.
        player.play(sample.pcm16.copyOf(), sample.sampleRate) { heard -> played(mine, heard) }
    }

    /** Stops the sample that plays; it can be played again. */
    @Synchronized fun silence() {
        if (whenHeard != null) finish(true)
    }

    /** Goes silent and wipes the samples. A run in progress may still add its own. */
    @Synchronized fun wipe() {
        silence()
        samples.values.forEach { it.close() }
        samples.clear()
    }

    /** [wipe], and a run in progress adds nothing any more. */
    @Synchronized fun stop() {
        begin()
    }

    @Synchronized private fun played(mine: Long, heard: Boolean) {
        if (mine == playback) finish(heard)
    }

    private fun finish(heard: Boolean) {
        playback++
        val done = whenHeard
        whenHeard = null
        player.stop() // also frees the output after the last of it was heard
        focus.abandon()
        done?.invoke(heard)
    }
}
