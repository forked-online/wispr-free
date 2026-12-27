package online.forked.wisprfree.dictation.compare

import java.util.concurrent.CompletableFuture
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class HelperProcessTest {
    /** The app's main looper: what is posted waits until the test lets it run. */
    private val main = ArrayDeque<() -> Unit>()
    private val timers = mutableListOf<Pair<Long, () -> Unit>>()
    private val result = CompletableFuture<String>()
    private var alive = true
    private val app = HelperAnswer({ main.addLast(it) }, "failed") { result.complete(it) }
    private val exit = HelperExit({ delay, task -> timers += delay to task }) {
        assertTrue("ends once", alive)
        alive = false
        app.died() // Binder tells the app at once, on another thread than its replies
    }

    private fun runMain() { while (true) (main.removeFirstOrNull() ?: return)() }

    /** The helper's reply, delivered when the main looper gets to it. */
    private fun reply(read: () -> String = { "measured" }) {
        main.addLast { app.replied(read, exit::acknowledged) }
        exit.answered()
    }

    @Test fun theHelperLivesUntilItsDelayedReplyWasCopied() {
        reply { assertTrue("the shared memory's owner is alive", alive); "measured" }
        assertTrue("the main looper is busy", alive)
        assertFalse(result.isDone)
        runMain()
        assertFalse(alive)
        assertEquals("measured", result.get())
        timers.single().second() // the safety timeout finds nothing left to do
    }

    @Test fun aReplyThatIsWaitingBeatsTheDeathOfItsHelper() {
        reply()
        timers.single().second() // the app took longer than the helper waits
        assertFalse(alive)
        assertFalse("death alone decides nothing yet", result.isDone)
        runMain()
        assertEquals("measured", result.get())
    }

    @Test fun withoutAnAcknowledgementTheHelperEndsAfterTwoSeconds() {
        exit.answered()
        assertEquals(2_000L, timers.single().first)
        timers.single().second()
        assertFalse(alive)
    }

    @Test fun aHelperThatDiesWithoutAReplyFails() {
        app.died()
        runMain()
        assertEquals("failed", result.get())
    }

    @Test fun anUnreadableReplyFailsAndStillLetsTheHelperEnd() {
        reply { error("bad parcel") }
        runMain()
        assertEquals("failed", result.get())
        assertFalse(alive)
    }

    /** What [AndroidSharedPcm] does when the recording's memory stays writable. */
    @Test fun aRecordingThatStaysWritableIsWipedAndGoesToNoModel() {
        val copy = ByteArray(2)
        var closed = 0
        val shared = object : SharedPcm {
            override fun close() { copy.fill(0); closed++ }
        }
        val run = CompareRun(
            runModel = { _, _ -> error("must not run") },
            share = { pcm -> shared.sealedAfter({ pcm.copyInto(copy) }, { false }) },
        )
        assertEquals(listOf(CompareOutcome.Failed), run.run(byteArrayOf(1, 2), listOf("a")).map { it.outcome })
        assertEquals(listOf<Byte>(0, 0), copy.toList())
        assertEquals(1, closed)
    }

    private class Memory : AutoCloseable {
        var closed = 0
        override fun close() { closed++ }
    }

    @Test fun memoryIsHandedOutOnlyOnceNobodyCanWriteToIt() {
        val sealed = Memory()
        assertEquals(sealed, sealed.sealedAfter(write = {}, protect = { true }))
        assertEquals(0, sealed.closed)
        for (broken in listOf<Pair<() -> Unit, () -> Boolean>>(
            Pair({}, { false }), Pair({ error("map") }, { true }), Pair({}, { error("protect") }),
        )) {
            val memory = Memory()
            assertThrows(IllegalStateException::class.java) { memory.sealedAfter(broken.first, broken.second) }
            assertEquals(1, memory.closed)
        }
    }
}
