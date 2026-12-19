package online.forked.wisprfree.dictation.session

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AiFlowTest {
    @Test fun eachModeKeepsTheSpokenTextAndOnlyGenerateGetsFieldContext() {
        val draft = "existing draft"
        val calls = mutableListOf<RewriteInput>()
        val fake = RewriteCall { input -> calls += input; "rewritten ${input.mode}" }
        for (mode in listOf(RewriteMode.Generate, RewriteMode.Polish)) {
            val input = rewriteInput(mode, "spoken", draft)
            assertEquals("rewritten $mode", executeRewrite(input, fake).text)
            assertEquals("spoken", calls.last().spoken)
            assertEquals(if (mode == RewriteMode.Generate) draft else "", calls.last().context)
        }
    }

    @Test fun generateContextKeepsOnlyTheLastTwoThousandCharacters() {
        val field = "x".repeat(2_001)
        assertEquals("x".repeat(2_000), rewriteInput(RewriteMode.Generate, "instruction", field).context)
    }

    @Test fun everyRewriteFailurePreservesTheTranscriptAndExplainsTheFallback() {
        for (failure in RewriteFailure.entries) {
            val fake = RewriteCall { throw RewriteException(failure) }
            val outcome = executeRewrite(RewriteInput(RewriteMode.Polish, "spoken words", ""), fake)
            assertEquals("spoken words", outcome.text)
            assertEquals(failure, outcome.failure)
            assertTrue(outcome.explanation.isNotBlank())
        }
    }

    @Test fun successUsesTheRewrittenText() {
        assertEquals(RewriteOutcome("rewritten", null, ""), rewriteOutcome("spoken", Result.success("rewritten")))
    }

    @Test fun undoOnlyRestoresWhenTheInsertedValueIsStillInTheField() {
        assertEquals("before", undoText("before", "after", "after"))
        assertEquals(null, undoText("before", "after", "new user text"))
    }

    @Test fun holdTapAndDragHaveDistinctActions() {
        assertEquals(GestureAction.TAP, classifyGesture(399, movedPastSlop = false))
        assertEquals(GestureAction.HOLD_MENU, classifyGesture(400, movedPastSlop = false))
        assertEquals(GestureAction.DRAG, classifyGesture(900, movedPastSlop = true))
        assertFalse(classifyGesture(400, movedPastSlop = true) == GestureAction.HOLD_MENU)
    }
}
