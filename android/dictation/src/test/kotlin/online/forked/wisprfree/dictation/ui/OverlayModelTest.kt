package online.forked.wisprfree.dictation.ui

import online.forked.wisprfree.dictation.session.InsertProblem
import online.forked.wisprfree.dictation.session.Phase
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
        assertEquals(Overlay.Bubble(true), overlayFor(SessionState(phase = Phase.Inserted(1))))
        val card = overlayFor(SessionState(phase = Phase.Fallback(1, "secret", InsertProblem.FIELD_GONE)))
        assertEquals(Overlay.Card(InsertProblem.FIELD_GONE, "secret"), card)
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
}
