package online.forked.wisprfree.dictation.ui

import android.animation.ValueAnimator
import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.os.Build
import android.os.SystemClock
import android.os.Handler
import android.os.Looper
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
import online.forked.wisprfree.dictation.session.AiProfiles
import online.forked.wisprfree.dictation.session.GestureAction
import online.forked.wisprfree.dictation.session.RewriteMode
import online.forked.wisprfree.dictation.session.classifyGesture

/**
 * The floating window. It shows what [render] says and makes no decisions. It never takes focus,
 * so the keyboard stays open and the text box keeps its cursor.
 */
// A window has no parent, the bubble sits on the right, and DragListener does call performClick.
@SuppressLint("InflateParams", "RtlHardcoded", "ClickableViewAccessibility")
class OverlayWindow(service: AccessibilityService, private val actions: Actions) {
    interface Actions {
        fun start()
        /** Returns whether the menu opened. */
        fun hold(): Boolean
        fun chooseMode(mode: RewriteMode)
        fun closeMenu()

        /** The profiles with their colours, or null while AI writing is off. */
        fun profiles(): AiProfiles?
        fun chooseProfile(id: String)

        /** "More…" in a picker: the full lists live in the app. */
        fun openPickerApp()

        /** The downloaded models, the active one marked; read when the menu opens. */
        fun models(): List<ModelChoice>
        fun chooseModel(id: String)

        /** The downloaded voices, the active one marked, and how fast they read; read when the menu opens. */
        fun voices(): List<VoiceChoice>
        fun readingSpeed(): Float
        fun chooseVoice(id: String)
        fun cycleReadingSpeed()

        /** The app's list of voices, where each speaker can be heard. */
        fun openVoices()
        fun confirm()
        fun cancel()
        fun copyAgain(text: String)
        fun close()
        fun regenerate()
        fun undo()
        fun cycleProfile()
        fun dismissResult()
    }

    private val windows = service.getSystemService(WindowManager::class.java)
    private val serviceContext = service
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
    private var position = savedPosition(
        preferences.getString(SIDE, null)?.let { value -> OverlaySide.entries.firstOrNull { it.name == value } }
            ?: OverlaySide.RIGHT,
        preferences.getFloat(POSITION, 0.45f),
    )
    private val menu = MenuWindow(service, windows, actions)
    private var snapAnimator: ValueAnimator? = null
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
        root.findViewById<View>(R.id.regenerate).setOnClickListener { actions.regenerate() }
        root.findViewById<View>(R.id.undo).setOnClickListener { actions.undo() }
        root.findViewById<View>(R.id.profile_chip).setOnClickListener { actions.cycleProfile() }
        root.findViewById<View>(R.id.dismiss_result).setOnClickListener { actions.dismissResult() }
        transcript.movementMethod = ScrollingMovementMethod()
        timer.setOnChronometerTickListener {
            val nearTheLimit = SystemClock.elapsedRealtime() - it.base >= 110_000
            it.setTextColor(service.getColor(if (nearTheLimit) R.color.recording else R.color.white))
        }
    }

    fun render(overlay: Overlay) {
        timer.stop()
        transcript.text = ""
        val aiResult = overlay as? Overlay.AiCard
        // ponytail: read when the bubble is drawn, so a profile or colour changed in the app shows on
        // the next render; upgrade path: the app notifies the service when profiles.json changes.
        val profiles = if (overlay is Overlay.Bubble || overlay == Overlay.Menu) actions.profiles() else null
        val visible: View = when (overlay) {
            Overlay.Hidden -> return remove()
            is Overlay.Bubble -> bubble.apply {
                setBackgroundResource(if (overlay.inserted) R.drawable.bubble_inserted else R.drawable.bubble)
                foreground = profiles?.current?.let { profileRing(Color.parseColor(it.color), density) }
                contentDescription =
                    context.getString(if (overlay.inserted) R.string.overlay_inserted else R.string.overlay_start)
            }
            Overlay.Recording -> recording.also {
                level.clear()
                timer.base = SystemClock.elapsedRealtime()
                timer.start()
            }
            Overlay.Busy -> busy
            is Overlay.Rewriting -> busy.also {
                root.findViewById<TextView>(R.id.busy_label).setText(
                    if (overlay.mode == RewriteMode.Generate) R.string.overlay_writing else R.string.overlay_polishing,
                )
            }
            // The bubble stays as it is; the menu opens in its own window around it.
            Overlay.Menu -> bubble.apply {
                setBackgroundResource(R.drawable.bubble)
                foreground = profiles?.current?.let { profileRing(Color.parseColor(it.color), density) }
                contentDescription = context.getString(R.string.overlay_start)
            }
            is Overlay.Card -> card.also {
                root.findViewById<TextView>(R.id.reason).setText(overlay.reason.message())
                transcript.text = overlay.transcript
                transcript.scrollTo(0, 0)
            }
            is Overlay.AiCard -> card.also {
                root.findViewById<TextView>(R.id.reason).text = overlay.outcome.explanation.ifBlank {
                    serviceContext.getString(if (overlay.mode == RewriteMode.Generate) R.string.overlay_writing_done else R.string.overlay_polishing_done)
                }
                root.findViewById<TextView>(R.id.profile_chip).text = overlay.profile.ifBlank { serviceContext.getString(R.string.overlay_profile) }
                transcript.text = overlay.outcome.text
                transcript.scrollTo(0, 0)
            }
        }
        root.findViewById<View>(R.id.profile_chip).visibility = if (aiResult == null) View.GONE else View.VISIBLE
        root.findViewById<View>(R.id.ai_actions).visibility = if (aiResult == null) View.GONE else View.VISIBLE
        root.findViewById<View>(R.id.copy).visibility = if (aiResult == null) View.VISIBLE else View.GONE
        root.findViewById<View>(R.id.close).visibility = if (aiResult == null) View.VISIBLE else View.GONE
        for (view in listOf(bubble, recording, busy, card)) {
            view.visibility = if (view === visible) View.VISIBLE else View.GONE
        }
        place()
        if (overlay == Overlay.Menu) {
            val location = IntArray(2)
            bubble.getLocationOnScreen(location)
            // With AI writing off (perhaps turned off since the hold) the menu has no Generate, Polish or Profile.
            menu.show(
                location[0] + bubble.width / 2f, location[1] + bubble.height / 2f,
                profiles, actions.models(), actions.voices(), actions.readingSpeed(),
            )
        } else {
            menu.dismiss()
        }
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
        params.gravity = Gravity.TOP or (if (position.side == OverlaySide.LEFT) Gravity.LEFT else Gravity.RIGHT)
        params.x = dp(4)
        params.y = topFor(position.fraction, screenHeight(), root.measuredHeight)
        apply()
    }

    fun remove() {
        menu.dismiss()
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

    /** Drags in both dimensions, then slides to the nearer edge; a stationary touch is a tap. */
    private inner class DragListener(private val slop: Int) : View.OnTouchListener {
        private var downX = 0f
        private var downY = 0f
        private var startLeft = 0
        private var startTop = 0
        private var dragging = false
        private var downAt = 0L
        private var holdFired = false
        private val handler = Handler(Looper.getMainLooper())
        private val hold = Runnable {
            if (!dragging) {
                holdFired = true
                opened("runnable")
            }
        }

        private var view: View? = null

        private fun buzz(moment: HapticMoment) {
            view?.performHapticFeedback(hapticFor(moment, Build.VERSION.SDK_INT))
        }

        private fun opened(fired: String) {
            val open = actions.hold()
            Log.i("WisprFree", "hold menu fired=$fired elapsedMs=${SystemClock.uptimeMillis() - downAt} opened=$open")
            if (open) buzz(HapticMoment.MENU_OPENED)
        }

        private fun release(event: MotionEvent) {
            if (menu.release(event.rawX, event.rawY)) buzz(HapticMoment.PICKED)
        }

        override fun onTouch(view: View, event: MotionEvent): Boolean {
            this.view = view
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    snapAnimator?.cancel()
                    snapAnimator = null
                    val location = IntArray(2)
                    root.getLocationOnScreen(location)
                    downX = event.rawX
                    downY = event.rawY
                    startLeft = location[0]
                    startTop = params.y
                    dragging = false
                    holdFired = false
                    downAt = SystemClock.uptimeMillis()
                    handler.postDelayed(hold, 400L)
                    buzz(HapticMoment.TOUCH)
                }
                MotionEvent.ACTION_MOVE -> {
                    val movedX = event.rawX - downX
                    val moved = event.rawY - downY
                    if (holdFired) {
                        if (menu.hover(event.rawX, event.rawY)) buzz(HapticMoment.OPTION_CHANGED)
                        return true
                    }
                    if (abs(movedX) > slop || abs(moved) > slop) {
                        dragging = true
                        handler.removeCallbacks(hold)
                    }
                    if (dragging) {
                        val dragged = positionFor(
                            left = startLeft + movedX.toInt(),
                            top = startTop + moved.toInt(),
                            screenWidth = screenWidth(),
                            screenHeight = screenHeight(),
                            viewWidth = root.width,
                            viewHeight = root.height,
                        )
                        position = dragged
                        params.gravity = Gravity.TOP or Gravity.LEFT
                        params.x = (startLeft + movedX.toInt()).coerceIn(0, maxOf(screenWidth() - root.width, 0))
                        params.y = topFor(position.fraction, screenHeight(), root.height)
                        apply()
                    }
                }
                MotionEvent.ACTION_UP -> {
                    handler.removeCallbacks(hold)
                    if (dragging) snapToSide()
                    else if (holdFired) release(event)
                    else when (classifyGesture(SystemClock.uptimeMillis() - downAt, false)) {
                        GestureAction.TAP -> view.performClick()
                        GestureAction.HOLD_MENU -> {
                            opened("release")
                            release(event)
                        }
                        GestureAction.DRAG -> Unit
                    }
                }
                MotionEvent.ACTION_CANCEL -> {
                    handler.removeCallbacks(hold)
                    if (dragging) snapToSide()
                    else if (holdFired) actions.closeMenu()
                }
            }
            return true
        }

        private fun snapToSide() {
            val target = leftFor(position.side, screenWidth(), root.width, dp(4))
            val animator = ValueAnimator.ofInt(params.x, target).apply {
                duration = 180L
                addUpdateListener {
                    params.x = it.animatedValue as Int
                    apply()
                }
                addListener(object : android.animation.AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: android.animation.Animator) = finishSnap()
                })
            }
            snapAnimator = animator
            animator.start()
        }

        private fun finishSnap() {
            params.gravity = Gravity.TOP or (if (position.side == OverlaySide.LEFT) Gravity.LEFT else Gravity.RIGHT)
            params.x = dp(4)
            preferences.edit()
                .putString(SIDE, position.side.name)
                .putFloat(POSITION, position.fraction)
                .apply()
            apply()
            snapAnimator = null
        }
    }

    private companion object {
        const val POSITION = "position"
        const val SIDE = "side"
    }
}

/**
 * The 3 dp ring in the active profile's colour, just outside bubble.xml's 48 dp circle (which is
 * inset 4 dp in a 56 dp view). Shown only while AI writing is on.
 */
internal fun profileRing(color: Int, density: Float): Drawable = InsetDrawable(
    GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setStroke((3 * density).toInt(), color)
    },
    density.toInt().coerceAtLeast(1),
)
