package online.forked.wisprfree.dictation.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.PixelFormat
import android.graphics.Typeface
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
import android.widget.TextView
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.session.RewriteMode

/**
 * The hold menu: a full-screen window over the bubble's window that dims the screen and shows the
 * held icon with the three options around it (prototypes/hold-menu.html, layout A). It starts
 * untouchable, so the finger that held the bubble keeps sliding in the bubble's window, which
 * forwards screen coordinates to [hover] and [release]. After a release on no option it takes taps.
 */
// The root only closes the menu on a touch outside the options; each option has its own click.
@SuppressLint("ClickableViewAccessibility", "RtlHardcoded")
internal class MenuWindow(context: Context, private val windows: WindowManager, private val actions: OverlayWindow.Actions) {
    private val density = context.resources.displayMetrics.density
    private val modes = listOf(RewriteMode.Generate, RewriteMode.Polish, RewriteMode.Stt)
    private val root = FrameLayout(context).apply { setBackgroundColor(context.getColor(R.color.menu_dim)) }
    private val icon = ImageView(context).apply {
        setBackgroundResource(R.drawable.bubble)
        foreground = context.getDrawable(R.drawable.menu_ring)
        setImageResource(R.drawable.ic_colour_wave)
        scaleType = ImageView.ScaleType.CENTER
        scaleX = 1.08f
        scaleY = 1.08f
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val options = modes.map { mode ->
        ImageView(context).apply {
            setBackgroundResource(R.drawable.menu_option)
            scaleType = ImageView.ScaleType.CENTER
            elevation = dp(4).toFloat()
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
    }
    private val labels = modes.map { mode ->
        TextView(context).apply {
            setText(labelFor(mode))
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
    private var slots = emptyList<MenuSlot>()
    private var arranged = false
    private var hot: Int? = null

    init {
        root.addView(icon, FrameLayout.LayoutParams(dp(56), dp(56)))
        options.forEach { root.addView(it, FrameLayout.LayoutParams(dp(48), dp(48))) }
        labels.forEach { root.addView(it, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT)) }
        root.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) actions.closeMenu()
            true
        }
        root.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> if (!arranged) arrange() }
    }

    /** Opens the menu around the bubble whose centre is at ([centerX], [centerY]) on the screen. */
    fun show(centerX: Float, centerY: Float) {
        if (attached) return
        bubbleX = centerX
        bubbleY = centerY
        slots = emptyList()
        arranged = false
        setHot(null)
        params.flags = UNTOUCHABLE
        root.visibility = View.INVISIBLE
        window("add") {
            windows.addView(root, params)
            attached = true
        }
        root.post { if (!arranged) arrange() }
    }

    /** Focuses the option under the finger. True when focus moved to a new option (time for a tick). */
    fun hover(rawX: Float, rawY: Float): Boolean {
        val slot = slotAt(rawX, rawY, slots, dp(34).toFloat())
        if (slot == hot) return false
        setHot(slot)
        return slot != null
    }

    /** The finger left the screen: pick the option under it, or keep the menu open for a tap. */
    fun release(rawX: Float, rawY: Float) {
        if (!attached) return
        val slot = slotAt(rawX, rawY, slots, dp(34).toFloat())
        if (slot != null) {
            actions.chooseMode(modes[slot])
            return
        }
        setHot(null)
        params.flags = TOUCHABLE
        window("update") { windows.updateViewLayout(root, params) }
    }

    fun dismiss() {
        if (!attached) return
        attached = false
        window("remove") { windows.removeViewImmediate(root) }
    }

    /** Places everything once the window has a size and a position on the screen. */
    private fun arrange() {
        if (!attached || root.width == 0) return
        arranged = true
        val origin = IntArray(2)
        root.getLocationOnScreen(origin)
        val bounds = windows.currentWindowMetrics.bounds
        val unspecified = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        labels.forEach { it.measure(unspecified, unspecified) }
        slots = menuLayout(bubbleX, bubbleY, bounds.width(), bounds.height(), density, labels.map { it.measuredWidth.toFloat() })
        icon.translationX = bubbleX - origin[0] - dp(28)
        icon.translationY = bubbleY - origin[1] - dp(28)
        slots.forEachIndexed { index, slot ->
            val option = options[index]
            option.translationX = slot.x - origin[0] - dp(24)
            option.translationY = slot.y - origin[1] - dp(24)
            option.alpha = 0f
            option.scaleX = 0.3f
            option.scaleY = 0.3f
            val dx = bubbleX - slot.x
            val dy = bubbleY - slot.y
            option.translationX += dx
            option.translationY += dy
            option.animate()
                .translationXBy(-dx).translationYBy(-dy)
                .alpha(1f).scaleX(1f).scaleY(1f)
                .setStartDelay(10L + index * 40L)
                .setDuration(200L)
                .setInterpolator(OvershootInterpolator())
                .start()
            val label = labels[index]
            label.translationX = slot.labelX - origin[0] - label.measuredWidth / 2f
            label.translationY = slot.labelY - origin[1] - label.measuredHeight / 2f
            label.alpha = 0f
            label.animate().alpha(1f).setStartDelay(10L + index * 40L).setDuration(160L).start()
        }
        root.visibility = View.VISIBLE
    }

    private fun setHot(slot: Int?) {
        hot = slot
        options.forEachIndexed { index, option ->
            val on = index == slot
            option.setBackgroundResource(if (on) R.drawable.menu_option_hot else R.drawable.menu_option)
            if (arranged && option.alpha == 1f) {
                option.animate().scaleX(if (on) 1.18f else 1f).scaleY(if (on) 1.18f else 1f).setStartDelay(0L).setDuration(120L).start()
            }
            labels[index].setBackgroundResource(if (on) R.drawable.menu_label_hot else R.drawable.menu_label)
        }
    }

    private fun labelFor(mode: RewriteMode) = when (mode) {
        RewriteMode.Generate -> R.string.overlay_generate
        RewriteMode.Polish -> R.string.overlay_polish
        RewriteMode.Stt -> R.string.overlay_speech_to_text
    }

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
        const val TOUCHABLE = LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_LAYOUT_NO_LIMITS or LayoutParams.FLAG_LAYOUT_IN_SCREEN
        const val UNTOUCHABLE = TOUCHABLE or LayoutParams.FLAG_NOT_TOUCHABLE
    }
}
