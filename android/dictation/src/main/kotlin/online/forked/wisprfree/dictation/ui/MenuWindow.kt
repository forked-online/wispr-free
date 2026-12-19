package online.forked.wisprfree.dictation.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.View.MeasureSpec
import android.view.WindowManager
import android.view.WindowManager.LayoutParams
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.session.AiProfiles
import online.forked.wisprfree.dictation.session.RewriteMode

/**
 * The hold menu: a full-screen window over the bubble's window that dims the screen and shows the
 * held icon with four options around it: Generate, Polish, Speech to text and Profile
 * (prototypes/hold-menu.html, layout A). Focusing Profile fades the others and shows a column of
 * profile pills. It starts untouchable, so the finger that held the bubble keeps sliding in the
 * bubble's window, which forwards screen coordinates to [hover] and [release]. After a release on
 * nothing it takes taps: options and pills handle their own clicks, so the root's
 * tap-outside-closes listener never sees them.
 */
@SuppressLint("ClickableViewAccessibility", "RtlHardcoded")
internal class MenuWindow(private val context: Context, private val windows: WindowManager, private val actions: OverlayWindow.Actions) {
    private val density = context.resources.displayMetrics.density
    private val modes = listOf(RewriteMode.Generate, RewriteMode.Polish, RewriteMode.Stt)
    private val root = FrameLayout(context).apply { setBackgroundColor(context.getColor(R.color.menu_dim)) }
    private val icon = ImageView(context).apply {
        setBackgroundResource(R.drawable.bubble)
        setImageResource(R.drawable.ic_colour_wave)
        scaleType = ImageView.ScaleType.CENTER
        scaleX = 1.08f
        scaleY = 1.08f
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val profileDot = GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setSize(dp(20), dp(20))
        setStroke(dp(2), context.getColor(R.color.cream))
    }
    private val options = modes.map { mode ->
        option().apply {
            when (mode) {
                RewriteMode.Generate -> setImageResource(R.drawable.ic_sparkle)
                RewriteMode.Polish -> setImageResource(R.drawable.ic_wand)
                RewriteMode.Stt -> {
                    setImageResource(R.drawable.ic_mic)
                    imageTintList = ColorStateList.valueOf(context.getColor(R.color.cream))
                }
            }
            contentDescription = context.getString(labelFor(mode))
            setOnClickListener { actions.chooseMode(mode) }
        }
    } + option().apply {
        setImageDrawable(profileDot)
        setOnClickListener { openProfiles() }
    }
    private val labels = options.map {
        TextView(context).apply {
            setTextColor(context.getColor(R.color.cream))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.DEFAULT_BOLD
            setBackgroundResource(R.drawable.menu_label)
            setPadding(dp(8), dp(3), dp(8), dp(3))
            isSingleLine = true
            elevation = dp(4).toFloat()
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
    }
    private val params = LayoutParams(
        LayoutParams.MATCH_PARENT,
        LayoutParams.MATCH_PARENT,
        LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        UNTOUCHABLE,
        PixelFormat.TRANSLUCENT,
    ).apply { gravity = Gravity.TOP or Gravity.LEFT }
    private var attached = false
    private var bubbleX = 0f
    private var bubbleY = 0f
    private val origin = IntArray(2)
    private var profiles = AiProfiles("", emptyList())
    private var slots = emptyList<MenuSlot>()
    private var pills = emptyList<Pill>()
    private var pillViews = emptyList<View>()

    /** What each pill does: a profile id, or null for "More…". */
    private var pillTargets = emptyList<String?>()
    private var arranged = false

    /** Focus: 0..3 are the options, 4 and up the pills. */
    private var hot: Int? = null

    init {
        root.addView(icon, FrameLayout.LayoutParams(dp(56), dp(56)))
        options.forEach { root.addView(it, FrameLayout.LayoutParams(dp(48), dp(48))) }
        labels.forEach { root.addView(it, wrap()) }
        root.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) actions.closeMenu()
            true
        }
        root.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> if (!arranged) arrange() }
    }

    /** Opens the menu around the bubble whose centre is at ([centerX], [centerY]) on the screen. */
    fun show(centerX: Float, centerY: Float, profiles: AiProfiles) {
        if (attached) return
        bubbleX = centerX
        bubbleY = centerY
        this.profiles = profiles
        slots = emptyList()
        clearPills()
        arranged = false
        val current = profiles.current
        val color = current?.let { Color.parseColor(it.color) }
        icon.foreground = color?.let { profileRing(it, density) }
        color?.let { profileDot.setColor(it) }
        labels.forEachIndexed { index, label ->
            label.text = if (index < modes.size) context.getString(labelFor(modes[index])) else current?.name.orEmpty()
        }
        options[PROFILE].contentDescription = context.getString(R.string.overlay_profile_option, current?.name.orEmpty())
        setHot(null)
        params.flags = UNTOUCHABLE
        root.visibility = View.INVISIBLE
        window("add") {
            windows.addView(root, params)
            attached = true
        }
        root.post { if (!arranged) arrange() }
    }

    /** Focuses what is under the finger. True when focus moved to something new (time for a tick). */
    fun hover(rawX: Float, rawY: Float): Boolean {
        val target = targetAt(rawX, rawY)
        if (target == hot) return false
        setHot(target)
        if (target == PROFILE) openProfiles()
        return target != null
    }

    /** The finger left the screen: pick what is under it, or keep the menu open for a tap. */
    fun release(rawX: Float, rawY: Float) {
        if (!attached) return
        val target = targetAt(rawX, rawY)
        when {
            target == null -> setHot(null)
            target < PROFILE -> return actions.chooseMode(modes[target])
            target >= PILLS -> return pick(target - PILLS)
            else -> openProfiles()
        }
        params.flags = TOUCHABLE
        window("update") { windows.updateViewLayout(root, params) }
    }

    fun dismiss() {
        if (!attached) return
        attached = false
        window("remove") { windows.removeViewImmediate(root) }
    }

    private fun targetAt(rawX: Float, rawY: Float): Int? =
        pillAt(rawX, rawY, pills, density)?.let { it + PILLS } ?: slotAt(rawX, rawY, slots, dp(34).toFloat())

    private fun pick(pill: Int) {
        val id = pillTargets[pill]
        if (id == null) actions.moreProfiles() else actions.chooseProfile(id)
    }

    /** Places everything once the window has a size and a position on the screen. */
    private fun arrange() {
        if (!attached || root.width == 0) return
        arranged = true
        root.getLocationOnScreen(origin)
        val bounds = windows.currentWindowMetrics.bounds
        labels.forEach { it.measure(UNSPECIFIED, UNSPECIFIED) }
        slots = menuLayout(bubbleX, bubbleY, bounds.width(), bounds.height(), density, labels.map { it.measuredWidth.toFloat() })
        icon.translationX = bubbleX - origin[0] - dp(28)
        icon.translationY = bubbleY - origin[1] - dp(28)
        slots.forEachIndexed { index, slot ->
            val option = options[index]
            val dx = bubbleX - slot.x
            val dy = bubbleY - slot.y
            option.translationX = slot.x - origin[0] - dp(24) + dx
            option.translationY = slot.y - origin[1] - dp(24) + dy
            option.alpha = 0f
            option.scaleX = 0.3f
            option.scaleY = 0.3f
            option.animate()
                .translationXBy(-dx).translationYBy(-dy)
                .alpha(1f).scaleX(1f).scaleY(1f)
                .setStartDelay(10L + index * 35L)
                .setDuration(200L)
                .setInterpolator(OvershootInterpolator())
                .start()
            val label = labels[index]
            label.translationX = slot.labelX - origin[0] - label.measuredWidth / 2f
            label.translationY = slot.labelY - origin[1] - label.measuredHeight / 2f
            label.alpha = 0f
            label.animate().alpha(1f).setStartDelay(10L + index * 35L).setDuration(160L).start()
        }
        root.visibility = View.VISIBLE
    }

    /** Fades the other options and shows up to six pills; with more profiles the sixth is "More…". */
    private fun openProfiles() {
        if (pillViews.isNotEmpty() || slots.size <= PROFILE) return
        val many = profiles.profiles.size > MAX_PILLS
        val shown = if (many) profiles.profiles.take(MAX_PILLS - 1) else profiles.profiles
        pillTargets = shown.map { it.id } + if (many) listOf(null) else emptyList()
        pillViews = shown.map { pill(it.name, Color.parseColor(it.color), it.id == profiles.active) } +
            if (many) listOf(pill(context.getString(R.string.overlay_more_profiles), null, false)) else emptyList()
        pillViews.forEach { it.measure(UNSPECIFIED, UNSPECIFIED) }
        val bounds = windows.currentWindowMetrics.bounds
        pills = pillColumn(bubbleX, slots[PROFILE].y, bounds.width(), bounds.height(), density, pillViews.map { it.measuredWidth.toFloat() })
        for (index in 0 until PROFILE) {
            options[index].animate().alpha(0.25f).setStartDelay(0L).setDuration(150L).start()
            labels[index].animate().alpha(0f).setStartDelay(0L).setDuration(150L).start()
        }
        pills.forEachIndexed { index, pill ->
            val view = pillViews[index]
            root.addView(view, wrap())
            view.translationX = pill.x - origin[0] - pill.width / 2
            view.translationY = pill.y - origin[1] - view.measuredHeight / 2f
            view.alpha = 0f
            view.scaleX = 0.6f
            view.scaleY = 0.6f
            view.animate().alpha(1f).scaleX(1f).scaleY(1f).setStartDelay(10L + index * 30L).setDuration(180L)
                .setInterpolator(OvershootInterpolator()).start()
            val target = index
            view.setOnClickListener { pick(target) }
        }
    }

    private fun clearPills() {
        pillViews.forEach { root.removeView(it) }
        pillViews = emptyList()
        pillTargets = emptyList()
        pills = emptyList()
    }

    private fun setHot(target: Int?) {
        hot = target
        options.forEachIndexed { index, option ->
            val on = index == target
            option.setBackgroundResource(if (on) R.drawable.menu_option_hot else R.drawable.menu_option)
            if (arranged) option.animate().scaleX(if (on) 1.18f else 1f).scaleY(if (on) 1.18f else 1f).setStartDelay(0L).setDuration(120L).start()
            labels[index].setBackgroundResource(if (on) R.drawable.menu_label_hot else R.drawable.menu_label)
        }
        pillViews.forEachIndexed { index, view ->
            val on = index + PILLS == target
            (view.background as GradientDrawable).setColor(context.getColor(if (on) R.color.violet else R.color.ink))
            view.animate().scaleX(if (on) 1.08f else 1f).scaleY(if (on) 1.08f else 1f).setStartDelay(0L).setDuration(120L).start()
        }
    }

    private fun option() = ImageView(context).apply {
        setBackgroundResource(R.drawable.menu_option)
        scaleType = ImageView.ScaleType.CENTER
        elevation = dp(4).toFloat()
    }

    /** A 38 dp pill: colour dot (none for "More…") and name; the current profile gets a cream outline. */
    private fun pill(name: String, color: Int?, current: Boolean) = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(38)
        setPadding(dp(10), 0, dp(14), 0)
        elevation = dp(4).toFloat()
        background = GradientDrawable().apply {
            cornerRadius = dp(19).toFloat()
            setColor(context.getColor(R.color.ink))
            if (current) setStroke(dp(2), context.getColor(R.color.cream))
        }
        if (color != null) {
            addView(
                View(context).apply {
                    background = GradientDrawable().apply {
                        shape = GradientDrawable.OVAL
                        setColor(color)
                        setStroke(dp(2), context.getColor(R.color.cream))
                    }
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(dp(16), dp(16)).apply { marginEnd = dp(8) },
            )
        }
        addView(
            TextView(context).apply {
                text = name
                setTextColor(context.getColor(R.color.cream))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                typeface = Typeface.DEFAULT_BOLD
                isSingleLine = true
            },
        )
        contentDescription = if (color == null) context.getString(R.string.overlay_more_profiles_description) else name
    }

    private fun labelFor(mode: RewriteMode) = when (mode) {
        RewriteMode.Generate -> R.string.overlay_generate
        RewriteMode.Polish -> R.string.overlay_polish
        RewriteMode.Stt -> R.string.overlay_speech_to_text
    }

    private fun wrap() = FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT)

    /** The system can refuse, for example while the service is being turned off. */
    private fun window(step: String, action: () -> Unit) {
        try {
            action()
        } catch (error: RuntimeException) {
            Log.w("WisprFree", "menu $step error=${error.javaClass.simpleName}")
        }
    }

    private fun dp(value: Int) = (value * density).toInt()

    private companion object {
        const val PROFILE = 3
        const val PILLS = 4
        const val MAX_PILLS = 6
        val UNSPECIFIED = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        const val TOUCHABLE = LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_LAYOUT_NO_LIMITS or LayoutParams.FLAG_LAYOUT_IN_SCREEN
        const val UNTOUCHABLE = TOUCHABLE or LayoutParams.FLAG_NOT_TOUCHABLE
    }
}
