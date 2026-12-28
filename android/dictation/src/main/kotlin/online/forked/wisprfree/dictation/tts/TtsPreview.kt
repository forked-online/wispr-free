package online.forked.wisprfree.dictation.tts

/** What the app hears about a preview it asked for. [HEARD] also when it was stopped or replaced. */
enum class TtsPreviewReport { PLAYING, HEARD, FAILED }

/** A short phrase, about three seconds; every word is in Kokoro's lexicon. */
const val PREVIEW_TEXT = "Hello! Here is how your agent updates will sound on your phone."

/**
 * Speaks a sample with a speaker the user is about to choose (#144). Uses the voice that reading
 * uses, so no second one is in memory, but its own output: a text being read is paused and stays
 * where it was. All calls and callbacks belong on the main thread.
 */
class TtsPreview(
    private val engine: TtsEngineHolder,
    private val player: SpeechPlayer,
    private val focus: AudioFocus,
    private val reading: Reading,
    private val sample: () -> String,
) {
    interface Reading {
        /** True while a text is read, not while it is paused. */
        val isReading: Boolean
        fun pause()
    }

    private var report: ((TtsPreviewReport) -> Unit)? = null

    /** Changes with every preview and stop, so that older synthesis and playback count for nothing. */
    @Volatile private var current = 0L

    fun play(model: String, speaker: Int, speed: Float, report: (TtsPreviewReport) -> Unit) {
        stop()
        reading.pause()
        this.report = report
        val id = current
        if (!focus.request()) return end(TtsPreviewReport.FAILED)
        engine.synthesize(sample(), speed, { speaker }, { id == current }, model) { result ->
            val audio = result as? SynthesisResult.Audio
            when {
                id != current -> audio?.pcm16?.fill(0)
                audio == null || audio.pcm16.isEmpty() -> end(TtsPreviewReport.FAILED)
                else -> {
                    player.play(audio.pcm16, audio.sampleRate) { heard ->
                        if (id == current) end(if (heard) TtsPreviewReport.HEARD else TtsPreviewReport.FAILED)
                    }
                    report(TtsPreviewReport.PLAYING)
                }
            }
        }
    }

    /** Silent at once. Does nothing when there is no preview. */
    fun stop() = end(TtsPreviewReport.HEARD)

    fun shutdown() {
        stop()
        player.shutdown()
    }

    private fun end(how: TtsPreviewReport) {
        val tell = report ?: return
        report = null
        current++
        player.stop()
        focus.abandon()
        if (!reading.isReading) engine.releaseAfterUse()
        tell(how)
    }
}
