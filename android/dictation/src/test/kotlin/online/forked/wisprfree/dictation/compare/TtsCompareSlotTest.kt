package online.forked.wisprfree.dictation.compare

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class TtsCompareSlotTest {
    private var paused = false
    private var wipes = 0
    private var created = 0
    private val slot = TtsCompareSlot({ paused }, { wipes++ })

    private fun start(number: Long) = slot.start(number) {
        created++
        val helper = object : TtsHelper {
            override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
                answer(TtsCompareOutcome.Failed)
                return AutoCloseable {}
            }
        }
        TtsCompareRun(helper, { true }, { _, _ -> })
    }

    /** A cancelled run speaks no voice any more. */
    private fun assertCancelled(expected: Boolean, run: TtsCompareRun?) {
        val outcome = if (expected) TtsCompareOutcome.Skipped else TtsCompareOutcome.Failed
        assertEquals(listOf(outcome), run!!.run(listOf("a")).map { it.outcome })
    }

    @Test fun anOlderRunThatEndsLeavesTheNewerOneToBeCancelled() {
        val older = start(1)!!
        val newer = start(2)
        slot.finish(older)
        slot.cancelBefore(3)
        assertCancelled(true, older)
        assertCancelled(true, newer)
    }

    @Test fun aRunThatACancelOvertookNeverStarts() {
        slot.cancelBefore(2)
        assertNull(start(1))
        assertEquals("nothing made, so no older sample wiped either", 0, created)
        assertNotNull(start(3))
    }

    @Test fun aRunThatAWipeOvertookNeverStarts() {
        slot.wipeBefore(2)
        assertNull(start(1))
        assertEquals(0, created)
    }

    @Test fun aRunThatANewerOneOvertookNeverStarts() {
        val newer = start(2)
        assertNull(start(1))
        assertCancelled(false, newer)
    }

    @Test fun aRunThatArrivesWhilePausedNeverStarts() {
        paused = true
        assertNull(start(1))
        paused = false
        assertNotNull(start(2))
    }

    @Test fun aLateCancelOrWipeLeavesTheNewerRunAlone() {
        val newer = start(4)
        slot.cancelBefore(2)
        slot.wipeBefore(3)
        assertEquals(0, wipes)
        assertCancelled(false, newer)
    }

    @Test fun aWipeLetsTheRunGoOnAndDoesNotHideACancelItOvertook() {
        val run = start(1)
        slot.wipeBefore(3)
        assertEquals(1, wipes)
        slot.cancelBefore(2)
        assertCancelled(true, run)
    }
}
