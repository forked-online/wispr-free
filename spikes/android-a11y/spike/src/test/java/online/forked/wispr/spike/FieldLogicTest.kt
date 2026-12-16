package online.forked.wispr.spike

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FieldLogicTest {
    @Test
    fun eligibilityRequiresFocusedEditableSafeForeignField() {
        val eligible = FieldState(editable = true, focused = true, password = false, sensitive = false, ownPackage = false)
        assertTrue(FieldLogic.isEligible(eligible))
        assertFalse(FieldLogic.isEligible(eligible.copy(focused = false)))
        assertFalse(FieldLogic.isEligible(eligible.copy(editable = false)))
        assertFalse(FieldLogic.isEligible(eligible.copy(password = true)))
        assertFalse(FieldLogic.isEligible(eligible.copy(sensitive = true)))
        assertFalse(FieldLogic.isEligible(eligible.copy(ownPackage = true)))
    }

    @Test
    fun spliceReplacesSelectionAndUsesUtf16Offsets() {
        assertEquals("Hello brave world", FieldLogic.splice("Hello world", 6, 6, "brave "))
        assertEquals("Hello world", FieldLogic.splice("Hello brave world", 6, 12, ""))
        assertEquals("A🙂!B", FieldLogic.splice("A🙂B", 3, 3, "!"))
    }

    @Test(expected = IllegalArgumentException::class)
    fun spliceRejectsOffsetsThatSplitSurrogatePair() {
        FieldLogic.splice("🙂", 1, 1, "x")
    }

    @Test(expected = IllegalArgumentException::class)
    fun spliceRejectsOutOfBoundsSelection() {
        FieldLogic.splice("abc", 0, 4, "x")
    }
}
