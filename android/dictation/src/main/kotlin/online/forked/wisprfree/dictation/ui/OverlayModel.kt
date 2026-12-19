package online.forked.wisprfree.dictation.ui

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlin.math.sin
import online.forked.wisprfree.dictation.session.InsertProblem
import online.forked.wisprfree.dictation.session.Phase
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

/**
 * Places one option per label width (in menu order) on an arc around the icon, toward the screen's
 * horizontal middle; it opens downward near the top and upward near the bottom. Each label sits
 * further out along the same direction and is kept 6 dp inside the screen. Sizes follow
 * `prototypes/hold-menu.html`, layout A.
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
    val four = count >= 4
    val radius = (if (vertical == 0) (if (four) 100 else 86) else (if (four) 104 else 96)) * density
    // Middle: −50°..+50° for three, −60°..+60° from four; corners always span 90°.
    val span = if (vertical == 0) (if (four) 120.0 else 100.0) else 90.0
    val step = if (count > 1) span / (count - 1) else 0.0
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

/** One profile pill in the hold menu: centre and width, in screen pixels (38 dp high). */
data class Pill(val x: Float, val y: Float, val width: Float)

/**
 * A column of pills 46 dp apart, 170 dp from the icon toward the screen's middle and centred on
 * the Profile option's height ([profileY]), moved to stay 48 dp inside the top and bottom. A pill
 * keeps 6 dp from the sides; one wider than the screen is centred.
 */
fun pillColumn(
    bubbleCenterX: Float,
    profileY: Float,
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
    val top = (profileY - span / 2).coerceIn(lowestTop, highestTop)
    val towardMiddle = if (bubbleCenterX < screenWidth / 2f) 1f else -1f
    val x = bubbleCenterX + towardMiddle * 170 * density
    val margin = 6 * density
    return pillWidths.mapIndexed { index, width ->
        val lowest = width / 2 + margin
        val highest = screenWidth - width / 2 - margin
        Pill(if (lowest > highest) screenWidth / 2f else x.coerceIn(lowest, highest), top + index * gap, width)
    }
}

/** The pill under (x, y), with 6 dp of slack at the sides and 4 dp above and below. */
fun pillAt(x: Float, y: Float, pills: List<Pill>, density: Float): Int? =
    pills.indexOfLast { abs(x - it.x) <= it.width / 2 + 6 * density && abs(y - it.y) <= 23 * density }
        .takeIf { it >= 0 }
