package online.forked.wispr.spike

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.InputMethod
import android.graphics.PixelFormat
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

class DictationService : AccessibilityService() {
    private val worker = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val focusEvaluation = Runnable { evaluateFocusedNode() }
    private var bubble: View? = null
    private var inputMethod: InputMethod? = null
    private var lastFocusLogKey: String? = null

    override fun onCreateInputMethod(): InputMethod = InputMethod(this).also { inputMethod = it }

    override fun onServiceConnected() {
        Log.i("WisprSpike", "service=connected process=${android.app.Application.getProcessName()}")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null) return
        mainHandler.removeCallbacks(focusEvaluation)
        mainHandler.postDelayed(focusEvaluation, 60L)
    }

    private fun evaluateFocusedNode() {
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        if (node == null) {
            lastFocusLogKey = null
            hideBubble("no_focus")
            return
        }
        val isPassword = node.isPassword
        val sensitive = Build.VERSION.SDK_INT >= 34 && node.isAccessibilityDataSensitive
        val focused = node.isFocused
        val editable = node.isEditable
        val field = FieldState(editable, focused, isPassword, sensitive, node.packageName?.toString() == applicationContext.packageName)
        val logKey = listOf(
            node.windowId, node.hashCode(), node.packageName, node.className,
            editable, isPassword, node.isShowingHintText,
            node.textSelectionStart, node.textSelectionEnd, sensitive, focused,
        ).joinToString("|")
        if (logKey != lastFocusLogKey) {
            Log.i("WisprSpike", "focus package=${node.packageName} class=${node.className} editable=$editable password=$isPassword showingHint=${node.isShowingHintText} selStart=${node.textSelectionStart} selEnd=${node.textSelectionEnd}")
            lastFocusLogKey = logKey
        }
        if (FieldLogic.isEligible(field)) showBubble() else hideBubble("ineligible")
        node.recycle()
    }

    override fun onInterrupt() {
        mainHandler.removeCallbacks(focusEvaluation)
        hideBubble("interrupt")
    }

    private fun showBubble() {
        if (bubble != null) return
        val windowManager = getSystemService(WINDOW_SERVICE) as WindowManager
        val view = TextView(this).apply {
            text = "W"
            textSize = 20f
            gravity = Gravity.CENTER
            setTextColor(0xffffffff.toInt())
            setBackgroundColor(0xff6750a4.toInt())
            contentDescription = "Wispr dictation bubble"
        }
        val params = WindowManager.LayoutParams(dp(50), dp(50), WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
            PixelFormat.TRANSLUCENT).apply { gravity = Gravity.TOP or Gravity.END; x = dp(12); y = dp(250) }
        var downX = 0f
        var downY = 0f
        var startY = 0
        var dragged = false
        view.setOnTouchListener { _, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> { downX = event.rawX; downY = event.rawY; startY = params.y; true }
                MotionEvent.ACTION_MOVE -> {
                    if (kotlin.math.abs(event.rawY - downY) >= dp(8)) dragged = true
                    if (dragged) {
                        params.x = dp(12)
                        val maxY = (resources.displayMetrics.heightPixels - view.height).coerceAtLeast(0)
                        params.y = (startY + event.rawY - downY).toInt().coerceIn(0, maxY)
                        windowManager.updateViewLayout(view, params)
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (dragged) {
                        val (cx, cy) = bubbleCenter(view)
                        Log.i("WisprSpike", "bubble=dragged cx=$cx cy=$cy")
                    } else if (kotlin.math.abs(event.rawX - downX) < dp(8) && kotlin.math.abs(event.rawY - downY) < dp(8)) {
                        onBubbleTap()
                    }
                    dragged = false
                    true
                }
                else -> true
            }
        }
        var shownLogged = false
        val logShown = {
            if (!shownLogged && bubble === view && view.isLaidOut && view.width > 0 && view.height > 0) {
                shownLogged = true
                val (cx, cy) = bubbleCenter(view)
                Log.i("WisprSpike", "bubble=shown cx=$cx cy=$cy")
            }
        }
        view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> logShown() }
        try {
            windowManager.addView(view, params)
            bubble = view
            view.post { logShown() }
        } catch (error: Exception) {
            Log.e("WisprSpike", "bubble=error exception=${error.javaClass.simpleName} message=${error.message}")
        }
    }

    private fun bubbleCenter(view: View): Pair<Int, Int> {
        val location = IntArray(2)
        view.getLocationOnScreen(location)
        return Pair(location[0] + view.width / 2, location[1] + view.height / 2)
    }

    private fun hideBubble(reason: String) {
        bubble?.let {
            try { (getSystemService(WINDOW_SERVICE) as WindowManager).removeView(it) }
            catch (error: IllegalArgumentException) { Log.w("WisprSpike", "bubble=remove_error exception=${error.javaClass.simpleName}") }
        }
        if (bubble != null) Log.i("WisprSpike", "bubble=hidden reason=$reason")
        bubble = null
    }

    private fun onBubbleTap() {
        Log.i("WisprSpike", "bubble=tap")
        when (File(filesDir, "mode").takeIf(File::exists)?.readText()?.trim() ?: "toast") {
            "toast" -> Toast.makeText(this, "tapped", Toast.LENGTH_SHORT).show()
            "mic" -> worker.execute { MicCapture.capture() }
            "micfgs" -> {
                try { startForegroundService(android.content.Intent(this, MicForegroundService::class.java)) }
                catch (error: Exception) { Log.e("WisprSpike", "micfgs=start_error exception=${error.javaClass.simpleName} message=${error.message}") }
            }
            "commit", "settext" -> {
                val focused = findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
                if (focused == null) {
                    Log.i("WisprSpike", "insert=no_focus")
                } else {
                    try {
                        worker.execute { insertCurrentField(focused) }
                    } catch (error: RejectedExecutionException) {
                        focused.recycle()
                        Log.i("WisprSpike", "insert=worker_unavailable exception=${error.javaClass.simpleName}")
                    }
                }
            }
            else -> Log.w("WisprSpike", "mode=unknown")
        }
    }

    private fun insertCurrentField(node: AccessibilityNodeInfo) {
        try {
            if (!node.refresh()) { Log.i("WisprSpike", "insert=stale"); return }
            val focused = findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
            val sameFocusedNode = focused != null && focused == node && focused.isFocused && focused.isEditable &&
                !focused.isPassword && !(Build.VERSION.SDK_INT >= 34 && focused.isAccessibilityDataSensitive) &&
                focused.packageName?.toString() != applicationContext.packageName
            focused?.recycle()
            if (!sameFocusedNode) { Log.i("WisprSpike", "insert=focus_changed"); return }
            val showingHintBefore = node.isShowingHintText
            val before = if (showingHintBefore) "" else node.text?.toString() ?: ""
            val start = node.textSelectionStart
            val end = node.textSelectionEnd
            val valid = start >= 0 && end >= start && end <= before.length &&
                !splitsPair(before, start) && !splitsPair(before, end)
            if (!valid) { Log.i("WisprSpike", "insert=invalid_selection lenBefore=${before.length} selStart=$start selEnd=$end"); return }
            val insert = "hello from wispr"
            val expected = FieldLogic.splice(before, start, end, insert)
            val mode = File(filesDir, "mode").takeIf(File::exists)?.readText()?.trim() ?: "commit"
            var returned = false
            val expectedSelection = Math.addExact(start, insert.length)
            if (mode == "commit") {
                val connection = inputMethod?.currentInputConnection
                // AccessibilityInputConnection.commitText returns Unit, so this records connection availability.
                returned = connection != null
                connection?.commitText(insert, 1, null)
            } else {
                val args = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, expected) }
                returned = node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
                val selectionArgs = Bundle().apply {
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, expectedSelection)
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, expectedSelection)
                }
                if (returned) node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selectionArgs)
            }
            try {
                Thread.sleep(300)
            } catch (error: InterruptedException) {
                Thread.currentThread().interrupt()
                Log.i("WisprSpike", "insert=interrupted exception=${error.javaClass.simpleName}")
                return
            }
            if (!node.refresh()) { Log.i("WisprSpike", "insert=refresh_failed path=$mode returned=$returned"); return }
            val actual = if (node.isShowingHintText) "" else node.text?.toString() ?: ""
            val afterStart = node.textSelectionStart
            val afterEnd = node.textSelectionEnd
            Log.i("WisprSpike", "insert=checked path=$mode returned=$returned lenBefore=${before.length} lenAfter=${actual.length} expectedLen=${expected.length} textMatchesExpected=${actual == expected} selStart=$afterStart selEnd=$afterEnd expectedSel=$expectedSelection showingHintBefore=$showingHintBefore")
        } finally {
            node.recycle()
        }
    }

    private fun splitsPair(text: String, offset: Int): Boolean = offset > 0 && offset < text.length &&
        Character.isHighSurrogate(text[offset - 1]) && Character.isLowSurrogate(text[offset])

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        mainHandler.removeCallbacks(focusEvaluation)
        hideBubble("unbind")
        MicCapture.cancel()
        worker.shutdownNow()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        mainHandler.removeCallbacks(focusEvaluation)
        hideBubble("destroy")
        MicCapture.cancel()
        worker.shutdownNow()
        super.onDestroy()
    }
}
