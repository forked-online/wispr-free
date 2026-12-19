package online.forked.wisprfree.dictation.insertion

import online.forked.wisprfree.core.FieldSnapshot
import org.junit.Assert.assertEquals
import org.junit.Test

class FieldSnapshotTest {
    private var asked = 0

    private fun read(text: String, hint: Boolean, start: Int, end: Int = start, empty: Boolean? = true) =
        fieldSnapshot(text, hint, start, end) { asked++; empty }

    @Test fun hintReportedAsTextWithoutCursorIsEmpty() {
        assertEquals(FieldSnapshot("", 0, 0, false), read("Message", hint = false, start = -1))
        assertEquals(1, asked)
    }

    @Test fun textWithoutCursorStaysWhenTheConnectionHasText() {
        assertEquals(FieldSnapshot("Message", -1, -1, false), read("Message", hint = false, start = -1, empty = false))
    }

    @Test fun textWithoutCursorStaysWhenTheConnectionCannotTell() {
        assertEquals(FieldSnapshot("Message", -1, -1, false), read("Message", hint = false, start = -1, empty = null))
    }

    @Test fun reportedCursorNeverAsks() {
        assertEquals(FieldSnapshot("Message", 0, 0, false), read("Message", hint = false, start = 0))
        assertEquals(FieldSnapshot("Message", 2, 5, false), read("Message", hint = false, start = 2, end = 5))
        assertEquals(FieldSnapshot("Message", -1, 3, false), read("Message", hint = false, start = -1, end = 3))
        assertEquals(0, asked)
    }

    @Test fun hintFlagNeverAsks() {
        assertEquals(FieldSnapshot("", -1, -1, true), read("Message", hint = true, start = -1))
        assertEquals(0, asked)
    }

    @Test fun emptyTextNeverAsks() {
        assertEquals(FieldSnapshot("", -1, -1, false), read("", hint = false, start = -1))
        assertEquals(0, asked)
    }
}
