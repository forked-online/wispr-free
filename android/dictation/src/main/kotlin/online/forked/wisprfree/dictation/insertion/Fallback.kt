package online.forked.wisprfree.dictation.insertion

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.session.InsertProblem

/**
 * Copies the text. Not marked as sensitive: keyboards such as Gboard then show only `*****`
 * (user decision 2026-12-18, decision 0004). False if it failed.
 */
fun copyTranscript(context: Context, text: String): Boolean = try {
    val clip = ClipData.newPlainText(context.getString(R.string.clipboard_label), text)
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
    true
} catch (_: RuntimeException) {
    false
}

/** String resource that explains the problem and says that the text was copied. */
fun InsertProblem.message(): Int = when (this) {
    InsertProblem.FIELD_CHANGED -> R.string.insert_problem_field_changed
    InsertProblem.FIELD_GONE -> R.string.insert_problem_field_gone
    InsertProblem.FIELD_UNUSABLE -> R.string.insert_problem_field_unusable
    InsertProblem.UNCONFIRMED -> R.string.insert_problem_unconfirmed
}
