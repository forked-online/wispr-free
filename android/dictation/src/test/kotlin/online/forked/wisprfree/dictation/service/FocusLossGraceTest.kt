package online.forked.wisprfree.dictation.service

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FocusLossGraceTest {
    @Test fun onlyAnUnbrokenGapOf700MillisCounts() {
        val grace = FocusLossGrace()
        assertFalse(grace.missing(100))
        assertFalse(grace.missing(799))
        grace.found()
        assertFalse(grace.missing(900))
        assertFalse(grace.missing(1599))
        assertTrue(grace.missing(1600))
    }
}
