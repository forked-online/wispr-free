package online.forked.wisprfree.dictation.ui

import online.forked.wisprfree.dictation.session.InsertProblem
import online.forked.wisprfree.dictation.session.Phase
import online.forked.wisprfree.dictation.session.RewriteMode
import online.forked.wisprfree.dictation.session.RewriteOutcome
import online.forked.wisprfree.dictation.session.SessionState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class OverlayModelTest {
    @Test fun everyPhaseHasItsOverlay() {
        assertEquals(Overlay.Hidden, overlayFor(SessionState()))
        assertEquals(Overlay.Bubble(false), overlayFor(SessionState(focusedField = 1)))
        assertEquals(Overlay.Recording, overlayFor(SessionState(phase = Phase.Recording(1, 1))))
        assertEquals(Overlay.Busy, overlayFor(SessionState(phase = Phase.Transcribing(1, 1))))
        assertEquals(Overlay.Busy, overlayFor(SessionState(phase = Phase.Inserting(1))))
        assertEquals(Overlay.Menu, overlayFor(SessionState(phase = Phase.Choosing)))
        assertEquals(Overlay.Rewriting(RewriteMode.Generate), overlayFor(SessionState(phase = Phase.Rewriting(1, "spoken"), mode = RewriteMode.Generate)))
        assertEquals(Overlay.Bubble(true), overlayFor(SessionState(phase = Phase.Inserted(1))))
        val card = overlayFor(SessionState(phase = Phase.Fallback(1, "secret", InsertProblem.FIELD_GONE)))
        assertEquals(Overlay.Card(InsertProblem.FIELD_GONE, "secret"), card)
        assertEquals(
            Overlay.AiCard(RewriteOutcome("reply", null, ""), "Office", RewriteMode.Generate),
            overlayFor(SessionState(phase = Phase.AiResult(2, RewriteOutcome("reply", null, ""), RewriteMode.Generate, "Office"))),
        )
        assertFalse(card.toString().contains("secret"))
    }

    @Test fun positionStaysOnScreen() {
        assertEquals(950, topFor(0.5f, screenHeight = 2000, viewHeight = 100))
        assertEquals(1900, topFor(7f, screenHeight = 2000, viewHeight = 100))
        assertEquals(0, topFor(1f, screenHeight = 100, viewHeight = 200))
        assertEquals(0.5f, fractionFor(950, screenHeight = 2000, viewHeight = 100), 0.001f)
        assertEquals(0f, fractionFor(-20, screenHeight = 2000, viewHeight = 100), 0f)
        assertEquals(0f, fractionFor(5, screenHeight = 100, viewHeight = 100), 0f)
    }

    @Test fun draggedPositionSnapsToNearestSideAndClampsToScreen() {
        assertEquals(
            OverlayPosition(OverlaySide.LEFT, 0.5f),
            positionFor(left = 100, top = 950, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(
            OverlayPosition(OverlaySide.RIGHT, 1f),
            positionFor(left = 900, top = 5000, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(
            OverlayPosition(OverlaySide.LEFT, 0f),
            positionFor(left = -50, top = -20, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(4, leftFor(OverlaySide.LEFT, screenWidth = 1000, viewWidth = 100, edgeInset = 4))
        assertEquals(896, leftFor(OverlaySide.RIGHT, screenWidth = 1000, viewWidth = 100, edgeInset = 4))
    }

    @Test fun savedPositionIsClampedAndRestoresOnChangedScreen() {
        val saved = OverlayPosition(OverlaySide.LEFT, 0.5f)
        assertEquals(saved, savedPosition(saved.side, saved.fraction))
        assertEquals(OverlayPosition(OverlaySide.RIGHT, 1f), savedPosition(OverlaySide.RIGHT, 2f))
        assertEquals(950, topFor(saved.fraction, screenHeight = 2000, viewHeight = 100))
        assertEquals(450, topFor(saved.fraction, screenHeight = 1000, viewHeight = 100))
    }
}
