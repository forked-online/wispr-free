package online.forked.wisprfree.dictation.insertion

import android.accessibilityservice.AccessibilityService
import android.os.Bundle
import android.util.Log
import android.view.accessibility.AccessibilityNodeInfo
import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.dictation.service.isEligible
import online.forked.wisprfree.dictation.service.mapField

/** Reads and writes [node], the field captured when the recording started. */
class AccessibilityField(
    private val service: AccessibilityService,
    private val node: AccessibilityNodeInfo,
) : FieldAccess {
    override fun snapshot(): FieldSnapshot? {
        // commitText goes to whatever has focus, so this check protects every other field.
        if (service.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) != node) return null
        if (!node.refresh() || !isEligible(mapField(node, service.packageName))) return null
        return fieldSnapshot(
            text = node.text?.toString().orEmpty(),
            showingHint = node.isShowingHintText,
            selStart = node.textSelectionStart,
            selEnd = node.textSelectionEnd,
            isEmpty = ::connectionIsEmpty,
        )
    }

    /**
     * Null when the input connection may belong to another field. Focus was checked just before;
     * the connection must also have started for an editor of the same app.
     */
    private fun connectionIsEmpty(): Boolean? {
        val method = service.inputMethod ?: return null
        if (!method.currentInputStarted) return null
        if (method.currentInputEditorInfo?.packageName != node.packageName?.toString()) return null
        // One character each side is enough to tell; the text holds before, selection and after.
        val around = method.currentInputConnection?.getSurroundingText(1, 1, 0) ?: return null
        return around.text.isEmpty()
    }

    /** Needs `flagInputMethodEditor` in the service's XML. */
    override fun commitText(text: String): Boolean {
        val connection = service.inputMethod?.currentInputConnection ?: return false
        connection.commitText(text, 1, null)
        return true
    }

    override fun setText(full: String, cursorUtf16: Int): Boolean {
        val text = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, full)
        }
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, text)) return false
        val caret = Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursorUtf16)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursorUtf16)
        }
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, caret)) {
            Log.w("WisprFree", "insert caret not moved") // the text itself is in
        }
        return true
    }
}

/**
 * What a field holds. [isEmpty] asks the input connection whether the box is really empty; it is
 * a blocking call, and null means it cannot tell.
 */
internal fun fieldSnapshot(
    text: String,
    showingHint: Boolean,
    selStart: Int,
    selEnd: Int,
    isEmpty: () -> Boolean?,
): FieldSnapshot {
    if (showingHint) return FieldSnapshot("", selStart, selEnd, true)
    // Telegram (and probably WhatsApp) report the hint of an empty box as text, without the
    // hint flag and without a cursor. Only then is the blocking call worth it.
    val maybeHint = text.isNotEmpty() && selStart == -1 && selEnd == -1
    if (maybeHint && isEmpty() == true) return FieldSnapshot("", 0, 0, false)
    return FieldSnapshot(text, selStart, selEnd, false)
}
