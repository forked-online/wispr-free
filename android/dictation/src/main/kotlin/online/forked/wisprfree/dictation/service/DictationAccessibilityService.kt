package online.forked.wisprfree.dictation.service

import android.accessibilityservice.AccessibilityService
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import online.forked.wisprfree.dictation.session.Event
import online.forked.wisprfree.dictation.session.Phase
import online.forked.wisprfree.dictation.session.SessionState
import online.forked.wisprfree.dictation.session.reduce

class DictationAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private var previousNode: AccessibilityNodeInfo? = null
    private var nextFieldId = 0L
    private var state = SessionState()
    private val evaluateFocus = Runnable { updateFocus() }

    override fun onServiceConnected() {
        Log.i(TAG, "service=connected")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null) return
        handler.removeCallbacks(evaluateFocus)
        handler.postDelayed(evaluateFocus, FOCUS_COALESCE_MILLIS)
    }

    private fun updateFocus() {
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        if (node == null) {
            previousNode = null
            apply(Event.FieldLost)
            return
        }
        val sameNode = previousNode?.equals(node) == true
        previousNode = node
        if (!sameNode) nextFieldId += 1L
        val field = mapField(node, packageName)
        apply(if (isEligible(field)) Event.FieldFocused(nextFieldId) else Event.FieldLost)
    }

    private fun apply(event: Event) {
        // Focus events alone cause no effects; carrying effects out arrives with the bubble and mic.
        state = reduce(state, event).state
    }

    override fun onInterrupt() {
        handler.removeCallbacks(evaluateFocus)
        apply(Event.FieldLost)
    }

    override fun onDestroy() {
        handler.removeCallbacks(evaluateFocus)
        previousNode = null
        apply(Event.ServiceStopped)
        super.onDestroy()
    }

    private companion object {
        const val TAG = "WisprFree"
        const val FOCUS_COALESCE_MILLIS = 60L
    }
}
