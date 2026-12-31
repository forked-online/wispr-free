package online.forked.wisprfree.dictation.compare

/** How long a helper waits for the app to say that it has read the answer; the app may be gone. */
private const val ACK_TIMEOUT_MILLIS = 2_000L

/**
 * The app's view of one helper process. Android reports a death at once, on a Binder thread, while
 * the helper's last reply may still wait for the main looper. So a death waits in line behind it
 * ([post] adds to the looper that brings the replies), and the first call of [answer] counts.
 */
class HelperAnswer<T>(
    private val post: (() -> Unit) -> Unit,
    private val failed: T,
    private val answer: (T) -> Unit,
) {
    /** [acknowledge] lets the helper end, so it comes after [read] has copied everything. */
    fun replied(read: () -> T, acknowledge: () -> Unit) {
        val outcome = try {
            read()
        } catch (_: Exception) {
            failed // the row says so
        }
        acknowledge()
        answer(outcome)
    }

    fun died() = post { answer(failed) }
}

/** The helper's side: it ends once the app has read its answer. All calls belong on one thread. */
class HelperExit(private val later: (Long, () -> Unit) -> Unit, private val end: () -> Unit) {
    private var ended = false

    fun answered() = later(ACK_TIMEOUT_MILLIS, ::acknowledged)

    fun acknowledged() {
        if (ended) return
        ended = true
        end()
    }
}

/** Fills this memory and makes it read-only. Closes it and throws when either fails. */
fun <T : AutoCloseable> T.sealedAfter(write: () -> Unit, protect: () -> Boolean): T {
    try {
        write()
        check(protect()) { "the memory stays writable" }
    } catch (error: Exception) {
        close()
        throw error
    }
    return this
}
