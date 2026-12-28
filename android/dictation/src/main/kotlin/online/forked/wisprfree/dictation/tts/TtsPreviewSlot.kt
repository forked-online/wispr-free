package online.forked.wisprfree.dictation.tts

/** The way to [TtsPreview] in the `:tts` process. */
interface TtsPreviewLink {
    /** Replaces the preview before. [report] is called on the main thread, at the latest when the process dies. */
    fun play(number: Long, model: String, speaker: Int, speed: Float, report: (TtsPreviewReport) -> Unit)
    fun stop()

    /** Nothing plays; the connection may go once the voice is no longer kept either. */
    fun rest()

    /** Ends everything now. */
    fun close()
}

/** [OVERTAKEN]: a stop, another preview or leaving the app came before the sound. */
enum class TtsPreviewStart { STARTED, OVERTAKEN, FAILED }

/**
 * The app's one preview at a time. Commands carry the number the UI gave them (`seq` in api.ts) and
 * can arrive in another order; one that a later command overtook starts nothing. Every question gets
 * exactly one answer. Main thread only.
 */
class TtsPreviewSlot(private val link: TtsPreviewLink, private val isPaused: () -> Boolean) {
    /** The highest number seen. */
    private var latest = 0L

    /** The preview being prepared or played; 0 when there is none. */
    private var current = 0L
    private var began: ((TtsPreviewStart) -> Unit)? = null
    private var ended: ((Boolean) -> Unit)? = null
    private var lastFailed = 0L

    fun play(number: Long, model: String, speaker: Int, speed: Float, began: (TtsPreviewStart) -> Unit) {
        if (number <= latest) return began(TtsPreviewStart.OVERTAKEN)
        latest = number
        if (isPaused()) return began(TtsPreviewStart.OVERTAKEN)
        finish(ok = true)
        current = number
        this.began = began
        link.play(number, model, speaker, speed) { onReport(number, it) }
    }

    /** [ended] gets false when the sound of preview [number] broke off by itself. */
    fun awaitEnd(number: Long, ended: (Boolean) -> Unit) {
        if (number != current) return ended(number != lastFailed)
        this.ended?.invoke(true)
        this.ended = ended
    }

    /** Ends every preview before [number]. */
    fun stop(number: Long) {
        latest = maxOf(latest, number)
        if (current == 0L || number < current) return
        finish(ok = true)
        link.stop()
        link.rest()
    }

    /** The app went to the background. */
    fun leave() {
        finish(ok = true)
        link.close()
    }

    private fun onReport(number: Long, report: TtsPreviewReport) {
        if (number != current) return
        when (report) {
            TtsPreviewReport.PLAYING -> {
                val tell = began
                began = null
                tell?.invoke(TtsPreviewStart.STARTED)
            }
            TtsPreviewReport.HEARD -> {
                finish(ok = true)
                link.rest()
            }
            TtsPreviewReport.FAILED -> {
                lastFailed = number
                finish(ok = false)
                link.rest()
            }
        }
    }

    private fun finish(ok: Boolean) {
        val unbegun = began
        val waiting = ended
        current = 0
        began = null
        ended = null
        unbegun?.invoke(if (ok) TtsPreviewStart.OVERTAKEN else TtsPreviewStart.FAILED)
        waiting?.invoke(ok)
    }
}
