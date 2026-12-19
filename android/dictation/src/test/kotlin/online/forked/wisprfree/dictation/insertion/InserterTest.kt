package online.forked.wisprfree.dictation.insertion

import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.dictation.session.InsertProblem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** Uses the real Rust `decide` and `verify`. */
class InserterTest {
    private val tasks = ArrayDeque<Pair<Long, () -> Unit>>()
    private val delays = mutableListOf<Long>()
    private val results = mutableListOf<InsertResult>()
    private val log = mutableListOf<String>()

    @Test fun emptyField() = assertInserted(field("", -1), "Hello.", "Hello.")
    @Test fun caretInTheMiddle() = assertInserted(field("Hi there", 3), "hello", "Hi hello there")
    @Test fun replacesTheSelection() = assertInserted(field("Hello world", 6, 11), "friend", "Hello friend")
    @Test fun hintIsNotText() = assertInserted(field("Message", 0, hint = true), "Hello.", "Hello.")

    @Test fun withoutInputConnectionSetsTheWholeText() {
        val field = field("a😀b", 3).apply { connected = false }
        insert(field, "x")
        assertEquals(listOf(InsertResult.Inserted), results)
        assertEquals("a😀 x b", field.now!!.text)
        assertEquals("after the added space, in UTF-16 units", 6, field.now!!.selStart)
        assertEquals(1, field.writes)
    }

    @Test fun refusedSetTextIsUnusable() {
        val field = field("abc", 1).apply { connected = false; refuseSetText = true }
        insert(field, "x")
        assertFailed(InsertProblem.FIELD_UNUSABLE, field, writes = 0)
    }

    @Test fun editedWhileSpeaking() {
        val field = field("edited", 0)
        insert(field, "x", atStart = FieldSnapshot("before", 0, 0, false))
        assertFailed(InsertProblem.FIELD_CHANGED, field, writes = 0)
    }

    @Test fun editedWhileSwitchingToSetText() {
        val field = field("abc", 1).apply { connected = false; onNoConnection = { now = FieldSnapshot("new", 1, 1, false) } }
        insert(field, "x")
        assertFailed(InsertProblem.FIELD_CHANGED, field, writes = 0)
    }

    @Test fun fieldGone() {
        val field = field("abc", 1)
        val start = field.now!!
        field.now = null
        insert(field, "x", start)
        assertFailed(InsertProblem.FIELD_GONE, field, writes = 0)
    }

    @Test fun slowEditorIsCheckedAgainButWrittenOnce() {
        val field = field("abc", 1).apply { showWriteAtCheck = 3 }
        insert(field, "x")
        assertEquals(listOf(InsertResult.Inserted), results)
        assertEquals(1, field.writes)
        assertEquals("checks at 50, 150 and 300 ms", listOf(50L, 100L, 150L), delays)
    }

    @Test fun ignoredWriteIsUnconfirmedAndNotRepeated() {
        val field = field("abc", 1).apply { showWriteAtCheck = Int.MAX_VALUE }
        insert(field, "x")
        assertFailed(InsertProblem.UNCONFIRMED, field, writes = 1)
        assertEquals(600L, delays.sum())
    }

    @Test fun fieldGoneAfterTheWrite() {
        val field = field("abc", 1).apply { onWrite = { disappear() } }
        insert(field, "x")
        assertFailed(InsertProblem.UNCONFIRMED, field, writes = 1)
    }

    @Test fun errorBeforeTheWrite() {
        val field = field("abc", 1).apply { failRead = true }
        insert(field, "x")
        assertFailed(InsertProblem.FIELD_UNUSABLE, field, writes = 0)
    }

    @Test fun errorDuringTheWriteMayHaveWritten() {
        val field = field("abc", 1).apply { onWrite = { error("write") } }
        insert(field, "x")
        assertFailed(InsertProblem.UNCONFIRMED, field, writes = 1)
    }

    @Test fun errorAfterTheWrite() {
        val field = field("abc", 1).apply { onWrite = { failRead = true } }
        insert(field, "x")
        assertFailed(InsertProblem.UNCONFIRMED, field, writes = 1)
    }

    @Test fun neitherLogsNorChangesTheText() {
        val start = FieldSnapshot("secret draft", 12, 12, false)
        insert(FakeField(start.copy()), "secret words", start)
        assertEquals("secret draft", start.text)
        assertFalse(log.isEmpty())
        assertFalse(log.any { "secret" in it })
    }

    /** Like Telegram: an empty box reports its hint as text, with no hint flag and no cursor. */
    @Test fun hintReportedAsTextIsAnEmptyBox() {
        val box = HintAsTextBox(hintAfterWrite = 1)
        val atStart = box.snapshot()!!
        Inserter({ delay, task -> delays += delay; tasks += delay to task }, { log += it })
            .insert(atStart, box, "Hello.") { results += it }
        while (tasks.isNotEmpty()) tasks.removeFirst().second()
        assertEquals(listOf(InsertResult.Inserted), results)
        assertEquals("Hello.", box.content)
        assertEquals("the first check still saw the hint", listOf(50L, 100L), delays)
    }

    /** Snapshots go through the real [fieldSnapshot]; [hintAfterWrite] checks still show the hint. */
    private class HintAsTextBox(var hintAfterWrite: Int) : FieldAccess {
        var content = ""
        private var written = false

        override fun snapshot(): FieldSnapshot {
            val showHint = content.isEmpty() || (written && hintAfterWrite-- > 0)
            return if (showHint) fieldSnapshot("Message", false, -1, -1) { content.isEmpty() }
            else fieldSnapshot(content, false, content.length, content.length) { error("cursor was reported") }
        }

        override fun commitText(text: String): Boolean {
            content += text
            written = true
            return true
        }

        override fun setText(full: String, cursorUtf16: Int): Boolean = error("not used: commitText works")
    }

    private fun field(text: String, selStart: Int, selEnd: Int = selStart, hint: Boolean = false) =
        FakeField(FieldSnapshot(text, selStart, selEnd, hint))

    private fun insert(field: FakeField, transcript: String, atStart: FieldSnapshot = field.now!!.copy()) {
        val inserter = Inserter({ delay, task -> delays += delay; tasks += delay to task }, { log += it })
        inserter.insert(atStart, field, transcript) { results += it }
        while (tasks.isNotEmpty()) tasks.removeFirst().second()
    }

    private fun assertInserted(field: FakeField, transcript: String, expected: String) {
        insert(field, transcript)
        assertEquals(listOf(InsertResult.Inserted), results)
        assertEquals(expected, field.now!!.text)
        assertEquals(1, field.writes)
    }

    private fun assertFailed(problem: InsertProblem, field: FakeField, writes: Int) {
        assertEquals(listOf(InsertResult.Failed(problem)), results)
        assertEquals(writes, field.writes)
    }

    /** Really edits its text. [writes] counts writes the field accepted. */
    private class FakeField(var now: FieldSnapshot?) : FieldAccess {
        var connected = true
        var refuseSetText = false
        var failRead = false
        var showWriteAtCheck = 1
        var onWrite: FakeField.() -> Unit = {}
        var onNoConnection: FakeField.() -> Unit = {}
        var writes = 0
        private var pending: FieldSnapshot? = null
        private var checks = 0

        override fun snapshot(): FieldSnapshot? {
            if (failRead) error("read")
            if (pending != null && ++checks == showWriteAtCheck) now = pending
            return now?.copy()
        }

        override fun commitText(text: String): Boolean {
            if (!connected) { onNoConnection(); return false }
            val field = now!!
            val old = if (field.showingHint) "" else field.text
            val start = maxOf(field.selStart, 0)
            write(old.replaceRange(start, maxOf(field.selEnd, 0), text), start + text.length)
            return true
        }

        override fun setText(full: String, cursorUtf16: Int): Boolean {
            if (refuseSetText) return false
            write(full, cursorUtf16)
            return true
        }

        fun disappear() { now = null; pending = null }

        private fun write(text: String, caret: Int) {
            writes++
            pending = FieldSnapshot(text, caret, caret, false)
            onWrite()
        }
    }
}
