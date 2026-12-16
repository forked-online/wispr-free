package online.forked.wisprfree.dictation.service

/** Focus can vanish for a moment when a keyboard or window changes; only a longer gap counts. */
class FocusLossGrace(private val graceMillis: Long = 700L) {
    private var missingSince: Long? = null

    fun found() {
        missingSince = null
    }

    /** Returns true once focus has been missing for the whole grace period. */
    fun missing(nowMillis: Long): Boolean {
        val since = missingSince ?: nowMillis.also { missingSince = it }
        return nowMillis - since >= graceMillis
    }
}
