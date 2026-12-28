package online.forked.wisprfree.dictation.ui

import android.view.HapticFeedbackConstants
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlin.math.sin
import online.forked.wisprfree.dictation.session.InsertProblem
import online.forked.wisprfree.dictation.session.Phase
import online.forked.wisprfree.dictation.session.RewriteMode
import online.forked.wisprfree.dictation.session.SessionState

/** What floats on the screen. */
sealed interface Overlay {
    data object Hidden : Overlay
    data class Bubble(val inserted: Boolean) : Overlay
    data object Recording : Overlay
    data object Busy : Overlay
    data class Rewriting(val mode: online.forked.wisprfree.dictation.session.RewriteMode) : Overlay
    data object Menu : Overlay
    data class Card(val reason: InsertProblem, val transcript: String) : Overlay {
        override fun toString() = "Card(reason=$reason, transcriptLength=${transcript.length})"
    }
    data class AiCard(
        val outcome: online.forked.wisprfree.dictation.session.RewriteOutcome,
        val profile: String,
        val mode: online.forked.wisprfree.dictation.session.RewriteMode,
    ) : Overlay
}

enum class OverlaySide { LEFT, RIGHT }

data class OverlayPosition(val side: OverlaySide, val fraction: Float)

/** Chooses the nearer side from a dragged window's clamped horizontal position. */
fun positionFor(
    left: Int,
    top: Int,
    screenWidth: Int,
    screenHeight: Int,
    viewWidth: Int,
    viewHeight: Int,
): OverlayPosition {
    val maxLeft = maxOf(screenWidth - viewWidth, 0)
    val boundedLeft = left.coerceIn(0, maxLeft)
    val side = if (boundedLeft + viewWidth / 2f < screenWidth / 2f) OverlaySide.LEFT else OverlaySide.RIGHT
    return savedPosition(side, fractionFor(top.coerceIn(0, maxOf(screenHeight - viewHeight, 0)), screenHeight, viewHeight))
}

/** Normalizes persisted values so corrupt or older preference values remain on screen. */
fun savedPosition(side: OverlaySide, fraction: Float) = OverlayPosition(side, fraction.coerceIn(0f, 1f))

fun leftFor(side: OverlaySide, screenWidth: Int, viewWidth: Int, edgeInset: Int): Int {
    val maxLeft = maxOf(screenWidth - viewWidth, 0)
    return when (side) {
        OverlaySide.LEFT -> edgeInset.coerceIn(0, maxLeft)
        OverlaySide.RIGHT -> (maxLeft - edgeInset).coerceAtLeast(0)
    }
}

fun overlayFor(state: SessionState): Overlay = when (val phase = state.phase) {
    Phase.Ready -> if (state.focusedField == null) Overlay.Hidden else Overlay.Bubble(inserted = false)
    Phase.Choosing -> Overlay.Menu
    is Phase.Recording -> Overlay.Recording
    is Phase.Transcribing, is Phase.Inserting -> Overlay.Busy
    is Phase.Rewriting -> Overlay.Rewriting(state.mode)
    is Phase.Inserted -> Overlay.Bubble(inserted = true)
    is Phase.AiResult -> Overlay.AiCard(phase.outcome, phase.profile, phase.mode)
    is Phase.Fallback -> Overlay.Card(phase.reason, phase.transcript)
}

/**
 * The vertical position is kept as a fraction of the free space: 0 is the top, 1 the bottom. So it
 * still fits after a rotation and for the taller card.
 */
fun topFor(fraction: Float, screenHeight: Int, viewHeight: Int): Int =
    (fraction.coerceIn(0f, 1f) * maxOf(screenHeight - viewHeight, 0)).roundToInt()

fun fractionFor(top: Int, screenHeight: Int, viewHeight: Int): Float {
    val free = screenHeight - viewHeight
    return if (free <= 0) 0f else (top.toFloat() / free).coerceIn(0f, 1f)
}

/** One hold-menu option: its centre and its label's centre, in screen pixels. */
data class MenuSlot(val x: Float, val y: Float, val labelX: Float, val labelY: Float)

/** What the hold menu offers, in arc order. */
sealed interface MenuChoice {
    data class Mode(val mode: RewriteMode) : MenuChoice
    data object Profile : MenuChoice
    data object Model : MenuChoice

    /** The voice that reads aloud, and its speed. */
    data object Voice : MenuChoice
}

/** With AI writing off only speech to text and the model are left. */
fun menuChoices(aiOn: Boolean, hasVoices: Boolean = false): List<MenuChoice> =
    (if (aiOn) {
        listOf(RewriteMode.Generate, RewriteMode.Polish, RewriteMode.Stt).map(MenuChoice::Mode) +
            listOf(MenuChoice.Profile, MenuChoice.Model)
    } else {
        listOf(MenuChoice.Mode(RewriteMode.Stt), MenuChoice.Model)
    }) + if (hasVoices) listOf(MenuChoice.Voice) else emptyList()

/** A downloaded model as the hold menu lists it; [icon] names one of the overlay's drawings. */
data class ModelChoice(
    val id: String,
    val name: String,
    val icon: String?,
    val testing: Boolean,
    val measuredMs: Long?,
    val active: Boolean,
)

/** A downloaded voice as the hold menu lists it, with the speaker it reads with ("Heart · US F"). */
data class VoiceChoice(val id: String, val name: String, val speakerName: String, val active: Boolean)

/** At most [most] of the [voices], with the active one always among them. */
fun shownVoices(voices: List<VoiceChoice>, most: Int): List<VoiceChoice> {
    val active = voices.indexOfFirst { it.active }
    return if (active < most) voices.take(most) else voices.take(most - 1) + voices[active]
}

/** "0.9 s" when Compare measured it, then [testing] for Testing models, joined by " · ". */
fun modelNote(model: ModelChoice, testing: String): String {
    val tenths = model.measuredMs?.let { it / 100 + (it % 100 + 50) / 100 }
    return listOfNotNull(tenths?.let { "${it / 10}.${it % 10} s" }, testing.takeIf { model.testing }).joinToString(" · ")
}

/** The logo for a model without a drawing: the first two letters of its name. */
fun monogram(name: String): String {
    val trimmed = name.trim()
    val length = minOf(2, trimmed.codePointCount(0, trimmed.length))
    return trimmed.substring(0, trimmed.offsetByCodePoints(0, length))
}

/**
 * Places one option per label width (in menu order) on an arc around the icon, toward the screen's
 * horizontal middle; it opens downward near the top and upward near the bottom. The middle spans
 * ±70° for five or six options, ±60° for three or four and ±25° for two; a corner always spans 90°. The
 * radius grows so neighbours stay 56 dp apart. Each label sits further out along the same direction
 * and is kept 6 dp inside the screen. Sizes follow `prototypes/hold-menu.html` (`span`, `radius`).
 */
fun menuLayout(
    bubbleCenterX: Float,
    bubbleCenterY: Float,
    screenWidth: Int,
    screenHeight: Int,
    density: Float,
    labelWidths: List<Float>,
): List<MenuSlot> {
    val towardMiddle = if (bubbleCenterX < screenWidth / 2f) 1f else -1f
    val vertical = when {
        bubbleCenterY < 200 * density -> 1
        bubbleCenterY > screenHeight - 200 * density -> -1
        else -> 0
    }
    val count = labelWidths.size
    val half = when {
        vertical != 0 -> 45.0
        count >= 5 -> 70.0
        count == 2 -> 25.0
        else -> 60.0
    }
    val step = if (count > 1) 2 * half / (count - 1) else 0.0
    val fewest = if (vertical == 0) 100.0 else 104.0
    val radius = (if (step > 0) maxOf(fewest, ceil(56 / (2 * sin(Math.toRadians(step / 2))))) else fewest).toFloat() * density
    val labelRadius = radius + 32 * density
    val margin = 6 * density
    return labelWidths.mapIndexed { index, labelWidth ->
        val angle = Math.toRadians(vertical * 45.0 + (index - (count - 1) / 2.0) * step)
        val cos = cos(angle).toFloat()
        val sin = sin(angle).toFloat()
        val anchor = towardMiddle * cos
        val labelX = bubbleCenterX + towardMiddle * cos * labelRadius + anchor * labelWidth / 2
        val labelY = bubbleCenterY + sin * labelRadius + sin * 8 * density
        val lowest = labelWidth / 2 + margin
        val highest = maxOf(screenWidth - labelWidth / 2 - margin, lowest)
        MenuSlot(
            x = bubbleCenterX + towardMiddle * cos * radius,
            y = bubbleCenterY + sin * radius,
            labelX = labelX.coerceIn(lowest, highest),
            labelY = labelY + sign(labelY - bubbleCenterY) * maxOf(0f, 1 - abs(anchor)) * 6 * density,
        )
    }
}

/** The index of the slot nearest to (x, y) within [hitRadius], or null. */
fun slotAt(x: Float, y: Float, slots: List<MenuSlot>, hitRadius: Float): Int? =
    slots.indices
        .map { it to hypot(x - slots[it].x, y - slots[it].y) }
        .filter { it.second < hitRadius }
        .minByOrNull { it.second }
        ?.first

/** One pill in a hold-menu picker: centre and width, in screen pixels (38 dp high). */
data class Pill(val x: Float, val y: Float, val width: Float)

/**
 * A column of pills 46 dp apart beside the option that opened it, at ([optionX], [optionY]): the
 * edge nearest the option sits 34 dp from it toward the screen's middle, and the column is centred
 * on the option's height, moved to stay 48 dp inside the top and bottom. A pill keeps 6 dp from
 * the sides; one wider than the screen is centred.
 */
fun pillColumn(
    optionX: Float,
    optionY: Float,
    bubbleCenterX: Float,
    screenWidth: Int,
    screenHeight: Int,
    density: Float,
    pillWidths: List<Float>,
): List<Pill> {
    val gap = 46 * density
    val span = gap * (pillWidths.size - 1).coerceAtLeast(0)
    val edge = 48 * density + 19 * density
    val lowestTop = edge
    val highestTop = maxOf(screenHeight - edge - span, lowestTop)
    val top = (optionY - span / 2).coerceIn(lowestTop, highestTop)
    val towardMiddle = if (bubbleCenterX < screenWidth / 2f) 1f else -1f
    val near = optionX + towardMiddle * 34 * density
    val margin = 6 * density
    return pillWidths.mapIndexed { index, width ->
        val lowest = width / 2 + margin
        val highest = screenWidth - width / 2 - margin
        val x = near + towardMiddle * width / 2
        Pill(if (lowest > highest) screenWidth / 2f else x.coerceIn(lowest, highest), top + index * gap, width)
    }
}

/** The pill under (x, y), with 6 dp of slack at the sides and 4 dp above and below. */
fun pillAt(x: Float, y: Float, pills: List<Pill>, density: Float): Int? =
    pills.indexOfLast { abs(x - it.x) <= it.width / 2 + 6 * density && abs(y - it.y) <= 23 * density }
        .takeIf { it >= 0 }

/** A touch moment on the floating icon that gets one haptic pulse. */
enum class HapticMoment { TOUCH, MENU_OPENED, OPTION_CHANGED, PICKED }

/** The [HapticFeedbackConstants] pulse for [moment]; SEGMENT_TICK needs API 34. */
fun hapticFor(moment: HapticMoment, sdk: Int): Int = when (moment) {
    HapticMoment.TOUCH -> HapticFeedbackConstants.VIRTUAL_KEY
    HapticMoment.MENU_OPENED -> HapticFeedbackConstants.LONG_PRESS
    HapticMoment.OPTION_CHANGED -> if (sdk >= 34) HapticFeedbackConstants.SEGMENT_TICK else HapticFeedbackConstants.CLOCK_TICK
    HapticMoment.PICKED -> HapticFeedbackConstants.CONFIRM
}
