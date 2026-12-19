package online.forked.wisprfree.dictation.insertion

import online.forked.wisprfree.core.Caps
import online.forked.wisprfree.core.Decision
import online.forked.wisprfree.core.FallbackReason
import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.core.decide
import online.forked.wisprfree.core.verify
import online.forked.wisprfree.dictation.session.InsertProblem

/** The field that was focused when the recording started. Any call may throw. */
interface FieldAccess {
    /** Fresh content, or null once the field is gone, not focused or not allowed any more. */
    fun snapshot(): FieldSnapshot?

    /** False means there was no input connection and nothing was written. */
    fun commitText(text: String): Boolean

    /** False means the field refused and nothing was written. */
    fun setText(full: String, cursorUtf16: Int): Boolean
}

sealed interface InsertResult {
    data object Inserted : InsertResult
    data class Failed(val reason: InsertProblem) : InsertResult
}

/** When to look whether the text has landed; editors apply it a little later. */
private val CHECKS_AT_MILLIS = listOf(50L, 150L, 300L, 600L)

/**
 * Puts a transcript into a field the way Rust's `decide` says, then checks that it landed.
 *
 * It never writes twice: once a write may have happened, the only results are "inserted" and
 * "unconfirmed". [FieldSnapshot] and [Decision] print the user's text, so never log them.
 */
class Inserter(
    private val schedule: (delayMillis: Long, () -> Unit) -> Unit,
    private val log: (String) -> Unit,
) {
    /** Calls [done] exactly once. */
    fun insert(
        atStart: FieldSnapshot,
        field: FieldAccess,
        transcript: String,
        done: (InsertResult) -> Unit,
    ) {
        val finish = { result: InsertResult ->
            log("insert result=$result")
            done(result)
        }
        when (val write = write(atStart, field, transcript)) {
            is Write.NotWritten -> finish(InsertResult.Failed(write.reason))
            Write.Unknown -> finish(InsertResult.Failed(InsertProblem.UNCONFIRMED))
            is Write.Written -> check(write, field, attempt = 0, finish)
        }
    }

    private sealed interface Write {
        class NotWritten(val reason: InsertProblem) : Write
        class Written(val before: FieldSnapshot, val decision: Decision) : Write

        /** The write threw, so the text may or may not be there. */
        data object Unknown : Write
    }

    private fun write(atStart: FieldSnapshot, field: FieldAccess, transcript: String): Write {
        var writing = false
        try {
            for (hasInputConnection in listOf(true, false)) {
                val before = field.snapshot() ?: return Write.NotWritten(InsertProblem.FIELD_GONE)
                val decision = decide(atStart, before, transcript, Caps(hasInputConnection))
                if (decision is Decision.Fallback) return Write.NotWritten(problemFor(decision.reason))
                writing = true
                if (apply(decision, field)) return Write.Written(before, decision)
                writing = false
            }
            return Write.NotWritten(InsertProblem.FIELD_UNUSABLE)
        } catch (error: Exception) {
            log("insert error=${error.javaClass.simpleName}")
            return if (writing) Write.Unknown else Write.NotWritten(InsertProblem.FIELD_UNUSABLE)
        }
    }

    private fun apply(decision: Decision, field: FieldAccess): Boolean = when (decision) {
        is Decision.CommitText -> field.commitText(decision.text)
        // Fits: Rust limits the text to far less than Int.MAX_VALUE.
        is Decision.SetText -> field.setText(decision.full, Math.toIntExact(decision.cursorUtf16.toLong()))
        is Decision.Fallback -> false
    }

    private fun check(write: Write.Written, field: FieldAccess, attempt: Int, finish: (InsertResult) -> Unit) {
        val at = CHECKS_AT_MILLIS.getOrNull(attempt)
            ?: return finish(InsertResult.Failed(InsertProblem.UNCONFIRMED))
        schedule(at - if (attempt == 0) 0 else CHECKS_AT_MILLIS[attempt - 1]) {
            if (hasLanded(write, field)) finish(InsertResult.Inserted) else check(write, field, attempt + 1, finish)
        }
    }

    private fun hasLanded(write: Write.Written, field: FieldAccess): Boolean = try {
        field.snapshot()?.let { verify(write.decision, write.before, it) } ?: false
    } catch (error: Exception) {
        log("insert check error=${error.javaClass.simpleName}")
        false
    }
}

private fun problemFor(reason: FallbackReason) = when (reason) {
    FallbackReason.CHANGED -> InsertProblem.FIELD_CHANGED
    FallbackReason.NO_FIELD -> InsertProblem.FIELD_GONE
    FallbackReason.INVALID_SELECTION,
    FallbackReason.TEXT_TOO_LONG,
    FallbackReason.EMPTY_TRANSCRIPT,
    -> InsertProblem.FIELD_UNUSABLE
}
