package online.forked.wisprfree.dictation

import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.Caps
import online.forked.wisprfree.core.Decision
import online.forked.wisprfree.core.Engine
import online.forked.wisprfree.core.FallbackReason
import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.core.activeModel
import online.forked.wisprfree.core.decide
import online.forked.wisprfree.core.verify
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Proves that Kotlin reaches the Rust code; the rules themselves are tested in Rust. */
class BindingSmokeTest {
    @get:Rule
    val modelsRoot = TemporaryFolder()

    private val field = FieldSnapshot("Hi 😀there", 3, 5, false)

    @Test
    fun commitsThroughAnInputConnection() {
        val decision = decide(field, field, "hello", Caps(hasInputConnection = true))
        assertEquals(Decision.CommitText("hello "), decision)
        assertTrue(verify(decision, field, FieldSnapshot("Hi hello there", 9, 9, false)))
        assertFalse(verify(decision, field, field))
    }

    @Test
    fun setsTextWithTheCursorInKotlinStringUnits() {
        val cursorAfterEmoji = FieldSnapshot("a😀b", 3, 3, false)
        val decision = decide(cursorAfterEmoji, cursorAfterEmoji, "x", Caps(hasInputConnection = false))
        assertEquals(Decision.SetText("a😀 x b", 6u), decision)
        assertEquals("a😀 x ", (decision as Decision.SetText).full.substring(0, decision.cursorUtf16.toInt()))
    }

    @Test
    fun fallsBackWhenTheFieldIsGone() {
        assertEquals(
            Decision.Fallback(FallbackReason.NO_FIELD, "hello"),
            decide(field, null, "hello", Caps(hasInputConnection = true)),
        )
    }

    @Test
    fun reportsThatNoModelIsActive() {
        val root = modelsRoot.root.path
        assertNull(activeModel(root))
        assertThrows(BindException.NoActiveModel::class.java) { Engine.load(root) }
    }
}
