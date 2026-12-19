package online.forked.wisprfree.dictation.ui

import kotlin.math.roundToInt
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
