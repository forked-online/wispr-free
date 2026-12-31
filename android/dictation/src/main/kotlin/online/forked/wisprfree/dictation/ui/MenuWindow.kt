package online.forked.wisprfree.dictation.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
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
import online.forked.wisprfree.dictation.tts.speedText

/**
 * The hold menu: a full-screen window over the bubble's window that dims the screen and shows the
 * held icon with its actions. Focusing Profile, Model or Voice shows a picker beside that option.
 * It starts untouchable, so the finger that held the bubble keeps sliding in the
 * bubble's window, which forwards screen coordinates to [hover] and [release]. After a release on
 * nothing it takes taps: options and pills handle their own clicks, so the root's
 * tap-outside-closes listener never sees them.
 */
@SuppressLint("ClickableViewAccessibility", "RtlHardcoded")
internal class MenuWindow(private val context: Context, private val windows: WindowManager, private val actions: OverlayWindow.Actions) {
    private val density = context.resources.displayMetrics.density
    private val root = FrameLayout(context).apply { setBackgroundColor(context.getColor(R.color.menu_dim)) }
    private val icon = ImageView(context).apply {
        setBackgroundResource(R.drawable.bubble)
        setImageResource(R.drawable.ic_colour_wave)
        scaleType = ImageView.ScaleType.CENTER
        scaleX = 1.08f
        scaleY = 1.08f
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private var choices = emptyList<MenuChoice>()
    private var options = emptyList<FrameLayout>()
    private var labels = emptyList<TextView>()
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
    private var profiles: AiProfiles? = null
    private var models = emptyList<ModelChoice>()
    private var voices = emptyList<VoiceChoice>()
    private var readingSpeed = 1f
    private var slots = emptyList<MenuSlot>()
    private var pills = emptyList<Pill>()
    private var pillViews = emptyList<View>()
    private var pillActions = emptyList<() -> Unit>()
    private var pickerIndex: Int? = null

    private var arranged = false

    /** Focus indexes the options first, then the pills. */
    private var hot: Int? = null

    init {
        root.addView(icon, FrameLayout.LayoutParams(dp(56), dp(56)))
        root.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) actions.closeMenu()
            true
        }
        root.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> if (!arranged) arrange() }
    }

    /** Opens the menu around the bubble whose centre is at ([centerX], [centerY]) on the screen. */
    fun show(
        centerX: Float,
        centerY: Float,
        profiles: AiProfiles?,
        models: List<ModelChoice>,
        voices: List<VoiceChoice>,
        readingSpeed: Float,
    ) {
        if (attached) return
        bubbleX = centerX
        bubbleY = centerY
        this.profiles = profiles
        this.models = models
        this.voices = voices
        this.readingSpeed = readingSpeed
        arranged = false
        val profile = profiles?.current
        val active = models.firstOrNull { it.active }
        icon.foreground = profile?.let { profileRing(Color.parseColor(it.color), density) }

        choices = menuChoices(profiles != null, hasVoices = voices.isNotEmpty())
        val names = choices.map { choice ->
            when (choice) {
                is MenuChoice.Mode -> context.getString(labelFor(choice.mode))
                MenuChoice.Profile -> profile?.name ?: context.getString(R.string.overlay_profile)
                MenuChoice.Model -> active?.name ?: context.getString(R.string.overlay_model)
                MenuChoice.Voice -> voices.firstOrNull { it.active }?.name ?: context.getString(R.string.overlay_voice)
            }
        }
        options = choices.mapIndexed { index, choice ->
            val glyph = when (choice) {
                is MenuChoice.Mode -> modeIcon(choice.mode)
                MenuChoice.Profile -> profile?.let { dot(Color.parseColor(it.color), 20) }
                MenuChoice.Model -> active?.let(::modelLogo) ?: image(R.drawable.ic_model_globe)
                MenuChoice.Voice -> image(R.drawable.ic_tts_voice)
            }
            FrameLayout(context).apply {
                elevation = dp(4).toFloat()
                if (glyph != null) addView(glyph, FrameLayout.LayoutParams(
                    LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.CENTER,
                ))
                contentDescription = when (choice) {
                    is MenuChoice.Mode -> names[index]
                    MenuChoice.Profile -> context.getString(R.string.overlay_profile_option, names[index])
                    MenuChoice.Model -> context.getString(R.string.overlay_model_option, names[index])
                    MenuChoice.Voice -> context.getString(R.string.overlay_voice_option, names[index])
                }
                setOnClickListener { choose(index) }
                root.addView(this, FrameLayout.LayoutParams(dp(48), dp(48)))
            }
        }
        labels = names.map { name ->
            text(name, 12f).apply {
                setBackgroundResource(R.drawable.menu_label)
                setPadding(dp(8), dp(3), dp(8), dp(3))
                elevation = dp(4).toFloat()
                root.addView(this, wrap())
            }
        }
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
        if (target != null && target < choices.size && choices[target] !is MenuChoice.Mode) openPicker(target)
        return target != null
    }

    /**
     * The finger left the screen: pick what is under it, or keep the menu open for a tap.
     * True when it lifted on an option or pill.
     */
    fun release(rawX: Float, rawY: Float): Boolean {
        if (!attached) return false
        val target = targetAt(rawX, rawY)
        when {
            target == null -> setHot(null)
            target >= choices.size -> return true.also { pillActions[target - choices.size]() }
            choices[target] is MenuChoice.Mode -> return true.also { choose(target) }
            else -> openPicker(target)
        }
        params.flags = TOUCHABLE
        window("update") { windows.updateViewLayout(root, params) }
        return target != null
    }

    fun dismiss() {
        if (!attached) return
        attached = false
        window("remove") { windows.removeViewImmediate(root) }
        (options + labels + pillViews).forEach {
            it.animate().cancel()
            root.removeView(it)
        }
        options = emptyList()
        labels = emptyList()
        slots = emptyList()
        pills = emptyList()
        pillViews = emptyList()
        pillActions = emptyList()
        pickerIndex = null
    }

    private fun targetAt(rawX: Float, rawY: Float): Int? =
        pillAt(rawX, rawY, pills, density)?.let { it + choices.size }
            ?: slotAt(rawX, rawY, slots, dp(34).toFloat())?.takeIf { pickerIndex == null || it == pickerIndex }

    private fun choose(index: Int) {
        when (val choice = choices[index]) {
            is MenuChoice.Mode -> actions.chooseMode(choice.mode)
            MenuChoice.Profile, MenuChoice.Model, MenuChoice.Voice -> openPicker(index)
        }
    }

    /** Places everything once the window has a size and a position on the screen. */
    private fun arrange() {
        if (!attached || root.width == 0) return
        arranged = true
        root.getLocationOnScreen(origin)
        val bounds = windows.currentWindowMetrics.bounds
        labels.forEach { it.measure(maxWidth(bounds.width()), UNSPECIFIED) }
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

    private fun openPicker(index: Int) {
        if (pickerIndex != null) return
        val slot = slots.getOrNull(index) ?: return
        val entries = when (choices[index]) {
            MenuChoice.Profile -> profiles?.profiles.orEmpty().take(MAX_PILLS + 1).map { profile ->
                PickerEntry(profile.name, dot(Color.parseColor(profile.color), 16), profile.id == profiles?.active) {
                    actions.chooseProfile(profile.id)
                }
            }
            MenuChoice.Model -> models.take(MAX_PILLS + 1).map { model ->
                PickerEntry(
                    model.name, modelLogo(model), model.active,
                    modelNote(model, context.getString(R.string.overlay_testing)),
                ) { actions.chooseModel(model.id) }
            }
            MenuChoice.Voice -> voiceEntries()
            is MenuChoice.Mode -> return
        }
        val shown = when {
            entries.isEmpty() -> listOf(PickerEntry(context.getString(R.string.overlay_choose_model), null, false, pick = actions::openPickerApp))
            entries.size > MAX_PILLS -> entries.take(MAX_PILLS - 1) + PickerEntry(
                context.getString(R.string.overlay_more), null, false,
                description = context.getString(
                    if (choices[index] == MenuChoice.Model) R.string.overlay_more_models_description
                    else R.string.overlay_more_profiles_description,
                ),
                pick = actions::openPickerApp,
            )
            else -> entries
        }
        pickerIndex = index
        pillActions = shown.map { it.pick }
        pillViews = shown.map { pill(it) }
        val bounds = windows.currentWindowMetrics.bounds
        pillViews.forEach { it.measure(maxWidth(bounds.width()), UNSPECIFIED) }
        pills = pillColumn(slot.x, slot.y, bubbleX, bounds.width(), bounds.height(), density, pillViews.map { it.measuredWidth.toFloat() })
        options.indices.filter { it != index }.forEach { options[it].visibility = View.INVISIBLE }
        labels.forEach { it.visibility = View.INVISIBLE }
        pills.forEachIndexed { pillIndex, pill ->
            val view = pillViews[pillIndex]
            root.addView(view, wrap().apply { width = pill.width.toInt(); height = dp(38) })
            view.translationX = pill.x - origin[0] - pill.width / 2
            view.translationY = pill.y - origin[1] - dp(19)
            view.alpha = 0f
            view.scaleX = 0.6f
            view.scaleY = 0.6f
            view.animate().alpha(1f).scaleX(1f).scaleY(1f).setStartDelay(10L + pillIndex * 30L).setDuration(180L)
                .setInterpolator(OvershootInterpolator()).start()
            view.setOnClickListener { pillActions[pillIndex]() }
        }
    }

    /** The voices, the reading speed, and the way to the app, which also has the voices left out here. */
    private fun voiceEntries(): List<PickerEntry> {
        val speed = context.getString(R.string.tts_speed, speedText(readingSpeed))
        return shownVoices(voices, MAX_PILLS - 2).map { voice ->
            PickerEntry(voice.name, null, voice.active, voice.speakerName) { actions.chooseVoice(voice.id) }
        } + PickerEntry(
            context.getString(R.string.overlay_reading_speed, speed), null, false,
            description = context.getString(R.string.overlay_reading_speed_description, speed),
            pick = actions::cycleReadingSpeed,
        ) + PickerEntry(
            context.getString(R.string.overlay_preview_voices), null, false,
            description = context.getString(R.string.overlay_preview_voices_description),
            pick = actions::openVoices,
        )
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
            val on = index + choices.size == target
            (view.background as GradientDrawable).setColor(context.getColor(if (on) R.color.violet else R.color.ink))
            view.animate().scaleX(if (on) 1.08f else 1f).scaleY(if (on) 1.08f else 1f).setStartDelay(0L).setDuration(120L).start()
        }
    }

    private data class PickerEntry(
        val name: String,
        val logo: View?,
        val current: Boolean,
        val note: String = "",
        val description: String = listOf(name, note).filter(String::isNotBlank).joinToString(", "),
        val pick: () -> Unit,
    )

    private fun modeIcon(mode: RewriteMode) = image(
        when (mode) {
            RewriteMode.Generate -> R.drawable.ic_sparkle
            RewriteMode.Polish -> R.drawable.ic_wand
            RewriteMode.Stt -> R.drawable.ic_mic
        },
    ).apply {
        if (mode == RewriteMode.Stt) imageTintList = ColorStateList.valueOf(context.getColor(R.color.cream))
    }

    private fun image(resource: Int) = ImageView(context).apply {
        setImageResource(resource)
        scaleType = ImageView.ScaleType.CENTER
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    private fun modelLogo(model: ModelChoice): View = when (model.icon) {
        "bird" -> image(R.drawable.ic_model_bird)
        "moon" -> image(R.drawable.ic_model_moon)
        "globe" -> image(R.drawable.ic_model_globe)
        "deva" -> text("अ", 18f).apply { setTextColor(Color.rgb(255, 138, 61)) }
        "tamil" -> text("அ", 18f).apply { setTextColor(Color.rgb(224, 91, 214)) }
        else -> text(monogram(model.name), 14f)
    }

    private fun dot(color: Int, size: Int) = ImageView(context).apply {
        setImageDrawable(GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setSize(dp(size), dp(size))
            setColor(color)
            setStroke(dp(2), context.getColor(R.color.cream))
        })
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    private fun text(value: String, sp: Float) = TextView(context).apply {
        text = value
        setTextColor(context.getColor(R.color.cream))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        typeface = Typeface.DEFAULT_BOLD
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.END
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    private fun pill(entry: PickerEntry) = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(38)
        setPadding(dp(10), 0, dp(14), 0)
        elevation = dp(4).toFloat()
        background = GradientDrawable().apply {
            cornerRadius = dp(19).toFloat()
            setColor(context.getColor(R.color.ink))
            if (entry.current) setStroke(dp(2), context.getColor(R.color.cream))
        }
        entry.logo?.let {
            addView(it, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(8)
            })
        }
        addView(text(entry.name, 13f), LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, 1f))
        if (entry.note.isNotEmpty()) {
            addView(text(entry.note, 11f), LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                marginStart = dp(8)
            })
        }
        contentDescription = entry.description
        isSelected = entry.current
    }

    private fun maxWidth(screenWidth: Int) = MeasureSpec.makeMeasureSpec(
        (screenWidth - dp(12)).coerceAtLeast(0), MeasureSpec.AT_MOST,
    )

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
        const val MAX_PILLS = 6
        val UNSPECIFIED = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        const val TOUCHABLE = LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_LAYOUT_NO_LIMITS or LayoutParams.FLAG_LAYOUT_IN_SCREEN
        const val UNTOUCHABLE = TOUCHABLE or LayoutParams.FLAG_NOT_TOUCHABLE
    }
}
