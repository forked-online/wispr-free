package online.forked.wisprfree.dictation.service

import org.junit.Assert.assertEquals
import org.junit.Test

class FieldEligibilityTest {
    @Test
    fun allowsOnlyEditableFocusedSafeFields() {
        for (editable in listOf(false, true)) for (focused in listOf(false, true))
            for (password in listOf(false, true)) for (sensitive in listOf(false, true)) {
                assertEquals(editable && focused && !password && !sensitive,
                    isEligible(FieldInfo(editable, focused, password, sensitive, "other", false)))
            }
    }

    @Test
    fun rejectsOwnDeniedAndUnknownPackages() {
        val base = FieldInfo(true, true, false, false, "other", false)
        assertEquals(false, isEligible(base.copy(isOwnApp = true)))
        assertEquals(false, isEligible(base, setOf("other")))
        assertEquals(false, isEligible(base.copy(packageName = null)))
    }
}
