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
        val showingHint = node.isShowingHintText
        return FieldSnapshot(
            text = if (showingHint) "" else node.text?.toString().orEmpty(),
            selStart = node.textSelectionStart,
            selEnd = node.textSelectionEnd,
            showingHint = showingHint,
        )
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
