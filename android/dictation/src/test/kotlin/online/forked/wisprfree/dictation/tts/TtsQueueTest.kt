package online.forked.wisprfree.dictation.tts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TtsQueueTest {
    private val queue = TtsQueue()

    @Test fun textsComeOutInTheOrderTheyWereAdded() {
        assertTrue(queue.enqueue("a"))
        assertTrue(queue.enqueue("b"))
        assertEquals(2, queue.size)
        assertEquals("a", queue.popNext())
        assertEquals("a", queue.current)
        assertEquals("b", queue.popNext())
        assertNull(queue.popNext())
        assertNull(queue.current)
        assertEquals(0, queue.size)
    }

    @Test fun replaceSwapsTheTextBeingReadAndKeepsTheWaitingOnes() {
        queue.enqueue("a")
        queue.enqueue("b")
        queue.popNext()
        queue.replace("now")
        assertEquals("now", queue.current)
        assertEquals(1, queue.size)
        assertEquals("b", queue.popNext())
    }

    @Test fun refusesTheTwentyFirstWaitingText() {
        repeat(TtsQueue.MAX_QUEUE_ITEMS) { assertTrue(queue.enqueue("text $it")) }
        assertFalse(queue.enqueue("one more"))
        assertEquals(20, queue.size)
        assertEquals("text 0", queue.popNext())
        assertTrue(queue.enqueue("one more"))
    }

    @Test fun refusesBlankText() {
        assertFalse(queue.enqueue(""))
        assertFalse(queue.enqueue(" \n\t"))
        assertEquals(0, queue.size)
    }

    /** One character over the limit stays, so that Rust sees the text was cut and says so. */
    @Test fun cutsLongTextWithoutSplittingAnEmoji() {
        val limit = TtsQueue.MAX_TEXT_CHARS
        val exact = "a".repeat(limit)
        queue.replace(exact)
        assertEquals(exact, queue.current)
        queue.replace("😀".repeat(limit + 500))
        assertEquals("😀".repeat(limit + 1), queue.current)
        queue.enqueue("b".repeat(limit * 4))
        assertEquals(limit + 1, queue.popNext()!!.length)
    }

    /** Another app picks the length: only the part that is read may be copied. */
    @Test fun neverCopiesAHugeTextWhole() {
        val huge = object : CharSequence {
            override val length = Int.MAX_VALUE
            override fun get(index: Int) = 'a'
            override fun subSequence(startIndex: Int, endIndex: Int): CharSequence {
                assertTrue("$endIndex characters", endIndex <= 2 * (TtsQueue.MAX_TEXT_CHARS + 1))
                return "a".repeat(endIndex - startIndex)
            }
            override fun toString() = error("copied whole")
        }
        assertEquals(TtsQueue.MAX_TEXT_CHARS + 1, TtsQueue.bounded(huge).length)
    }

    /** Half an emoji (another app cut its text there) would make the Rust call throw. */
    @Test fun repairsBrokenText() {
        queue.replace("ok \uD83D")
        assertEquals("ok ?", queue.current)
    }

    @Test fun clearDropsEverything() {
        queue.replace("a")
        queue.enqueue("b")
        queue.clear()
        assertNull(queue.current)
        assertEquals(0, queue.size)
        assertNull(queue.popNext())
    }

    @Test fun neverPrintsText() {
        queue.replace("secret one")
        queue.enqueue("secret two")
        assertEquals("TtsQueue(currentLength=10, waiting=1)", queue.toString())
    }
}
