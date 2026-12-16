package online.forked.wisprfree.dictation.ui

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.PixelFormat
import android.os.SystemClock
import android.text.method.ScrollingMovementMethod
import android.util.Log
import android.view.Gravity
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewConfiguration
import android.view.WindowInsets
import android.view.WindowManager
import android.view.WindowManager.LayoutParams
import android.widget.Chronometer
import android.widget.ImageView
import android.widget.TextView
import kotlin.math.abs
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.insertion.message

/**
 * The floating window. It shows what [render] says and makes no decisions. It never takes focus,
 * so the keyboard stays open and the text box keeps its cursor.
 */
// A window has no parent, the bubble sits on the right, and DragListener does call performClick.
@SuppressLint("InflateParams", "RtlHardcoded", "ClickableViewAccessibility")
class OverlayWindow(service: AccessibilityService, private val actions: Actions) {
    interface Actions {
        fun start()
        fun confirm()
        fun cancel()
        fun copyAgain(text: String)
        fun close()
    }

    private val windows = service.getSystemService(WindowManager::class.java)
    private val preferences = service.getSharedPreferences("overlay", Context.MODE_PRIVATE)
    private val density = service.resources.displayMetrics.density
    private val root = LayoutInflater.from(service).inflate(R.layout.overlay, null)
    private val bubble: ImageView = root.findViewById(R.id.bubble)
    private val recording: View = root.findViewById(R.id.recording)
    private val busy: View = root.findViewById(R.id.busy)
    private val card: View = root.findViewById(R.id.card)
    private val timer: Chronometer = root.findViewById(R.id.timer)
    private val level: LevelView = root.findViewById(R.id.level)
    private val transcript: TextView = root.findViewById(R.id.transcript)
    private var fraction = preferences.getFloat(POSITION, 0.45f)
    private var attached = false

    private val params = LayoutParams(
        LayoutParams.WRAP_CONTENT,
        LayoutParams.WRAP_CONTENT,
        LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        LayoutParams.FLAG_NOT_FOCUSABLE,
        PixelFormat.TRANSLUCENT,
    ).apply {
        gravity = Gravity.TOP or Gravity.RIGHT
        x = dp(4)
    }

    init {
        bubble.setOnClickListener { actions.start() }
        bubble.setOnTouchListener(DragListener(ViewConfiguration.get(service).scaledTouchSlop))
        root.findViewById<View>(R.id.cancel).setOnClickListener { actions.cancel() }
        root.findViewById<View>(R.id.confirm).setOnClickListener { actions.confirm() }
        root.findViewById<View>(R.id.copy).setOnClickListener { actions.copyAgain(transcript.text.toString()) }
        root.findViewById<View>(R.id.close).setOnClickListener { actions.close() }
        transcript.movementMethod = ScrollingMovementMethod()
        timer.setOnChronometerTickListener {
            val nearTheLimit = SystemClock.elapsedRealtime() - it.base >= 110_000
            it.setTextColor(service.getColor(if (nearTheLimit) R.color.recording else R.color.white))
        }
    }

    fun render(overlay: Overlay) {
        timer.stop()
        transcript.text = ""
        val visible: View = when (overlay) {
            Overlay.Hidden -> return remove()
            is Overlay.Bubble -> bubble.apply {
                setBackgroundResource(if (overlay.inserted) R.drawable.bubble_inserted else R.drawable.bubble)
                contentDescription =
                    context.getString(if (overlay.inserted) R.string.overlay_inserted else R.string.overlay_start)
            }
            Overlay.Recording -> recording.also {
                level.clear()
                timer.base = SystemClock.elapsedRealtime()
                timer.start()
            }
            Overlay.Busy -> busy
            is Overlay.Card -> card.also {
                root.findViewById<TextView>(R.id.reason).setText(overlay.reason.message())
                transcript.text = overlay.transcript
                transcript.scrollTo(0, 0)
            }
        }
        for (view in listOf(bubble, recording, busy, card)) {
            view.visibility = if (view === visible) View.VISIBLE else View.GONE
        }
        place()
    }

    fun showLevel(value: Float) = level.add(value)

    /** Adds or moves the window. Also call it when the screen size changes. */
    fun place() {
        if (!attached && listOf(bubble, recording, busy, card).none { it.visibility == View.VISIBLE }) return
        val wide = bubble.visibility != View.VISIBLE
        val width = if (wide) minOf(screenWidth() - dp(20), dp(360)) else dp(56)
        root.measure(
            MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(screenHeight(), MeasureSpec.AT_MOST),
        )
        params.width = width
        params.y = topFor(fraction, screenHeight(), root.measuredHeight)
        apply()
    }

    fun remove() {
        for (view in listOf(bubble, recording, busy, card)) view.visibility = View.GONE
        timer.stop()
        transcript.text = ""
        if (!attached) return
        attached = false
        window("remove") { windows.removeViewImmediate(root) }
    }

    private fun apply() {
        if (attached) {
            window("update") { windows.updateViewLayout(root, params) }
        } else {
            window("add") {
                windows.addView(root, params)
                attached = true
            }
        }
    }

    /** The system can refuse, for example while the service is being turned off. */
    private fun window(step: String, action: () -> Unit) {
        try {
            action()
        } catch (error: RuntimeException) {
            Log.w("WisprFree", "overlay $step error=${error.javaClass.simpleName}")
        }
    }

    private fun dp(value: Int) = (value * density).toInt()

    private fun screenWidth() = windows.currentWindowMetrics.bounds.width()

    /** Between the system bars, where overlay coordinates start. */
    private fun screenHeight(): Int {
        val metrics = windows.currentWindowMetrics
        val bars = metrics.windowInsets.getInsetsIgnoringVisibility(
            WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
        )
        return metrics.bounds.height() - bars.top - bars.bottom
    }

    /** Moves the bubble up and down; a touch that doesn't move is a tap. */
    private inner class DragListener(private val slop: Int) : View.OnTouchListener {
        private var downY = 0f
        private var startTop = 0
        private var dragging = false

        override fun onTouch(view: View, event: MotionEvent): Boolean {
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downY = event.rawY
                    startTop = params.y
                    dragging = false
                }
                MotionEvent.ACTION_MOVE -> {
                    val moved = event.rawY - downY
                    if (abs(moved) > slop) dragging = true
                    if (dragging) {
                        fraction = fractionFor(startTop + moved.toInt(), screenHeight(), root.height)
                        params.y = topFor(fraction, screenHeight(), root.height)
                        apply()
                    }
                }
                MotionEvent.ACTION_UP -> if (dragging) savePosition() else view.performClick()
                MotionEvent.ACTION_CANCEL -> if (dragging) savePosition()
            }
            return true
        }

        private fun savePosition() = preferences.edit().putFloat(POSITION, fraction).apply()
    }

    private companion object {
        const val POSITION = "position"
    }
}
