package online.forked.wisprfree.dictation.tts

/** The text being read and those waiting for their turn. Kept in memory only. */
class TtsQueue {
    var current: String? = null
        private set
    private val waiting = ArrayDeque<String>()

    /** Waiting texts, without the one being read. */
    val size get() = waiting.size

    /** Puts [text] in place of the one being read. Waiting texts stay. */
    fun replace(text: String) {
        current = bounded(text)
    }

    /** False when the text is blank or the queue is full. */
    fun enqueue(text: String): Boolean {
        if (text.isBlank() || waiting.size >= MAX_QUEUE_ITEMS) return false
        waiting += bounded(text)
        return true
    }

    /** Moves on to the next waiting text and returns it. */
    fun popNext(): String? {
        current = waiting.removeFirstOrNull()
        return current
    }

    fun clear() {
        current = null
        waiting.clear()
    }

    /** Lengths only: never print what is read. */
    override fun toString() = "TtsQueue(currentLength=${current?.length ?: 0}, waiting=${waiting.size})"

    companion object {
        const val MAX_QUEUE_ITEMS = 20

        /** The limit of `prepareTtsSentences`, in Unicode characters. */
        const val MAX_TEXT_CHARS = 50_000

        /**
         * Keeps one character over the limit, so that Rust still sees that the text is too long and
         * ends it with "Text truncated." Half an emoji becomes "?": UniFFI throws on broken text.
         */
        fun bounded(text: CharSequence): String {
            // A character takes at most two places. Cut before `toString`, which copies the text.
            val start = text.subSequence(0, minOf(text.length, 2 * (MAX_TEXT_CHARS + 1))).toString()
            val cut = if (start.codePointCount(0, start.length) > MAX_TEXT_CHARS) {
                start.substring(0, start.offsetByCodePoints(0, MAX_TEXT_CHARS + 1))
            } else {
                start
            }
            return String(cut.toByteArray())
        }
    }
}
