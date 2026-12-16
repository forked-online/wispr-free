package online.forked.wisprfree.dictation.insertion

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.session.InsertProblem

/** Copies the text, marked as sensitive so that Android doesn't show a preview of it. */
fun copyTranscript(context: Context, text: String) {
    val clip = ClipData.newPlainText(context.getString(R.string.clipboard_label), text)
    clip.description.extras = PersistableBundle().apply {
        putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
    }
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
}

/** String resource that explains the problem and says that the text was copied. */
fun InsertProblem.message(): Int = when (this) {
    InsertProblem.FIELD_CHANGED -> R.string.insert_problem_field_changed
    InsertProblem.FIELD_GONE -> R.string.insert_problem_field_gone
    InsertProblem.FIELD_UNUSABLE -> R.string.insert_problem_field_unusable
    InsertProblem.UNCONFIRMED -> R.string.insert_problem_unconfirmed
}
