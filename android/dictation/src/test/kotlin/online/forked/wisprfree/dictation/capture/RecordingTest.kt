package online.forked.wisprfree.dictation.capture

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private val ALL_CALLS = listOf("start", "stop", "release")

class RecordingTest {
    private val events = Events()

    @Test fun meterLevels() {
        assertEquals(0f, meterLevel(shortArrayOf(0, 0), 2), 0f)
        assertEquals(1f, meterLevel(shortArrayOf(Short.MAX_VALUE), 1), 0f)
        assertEquals(0.5f, meterLevel(shortArrayOf(1036), 1), 0.01f) // -30 dBFS
        assertEquals(0f, meterLevel(shortArrayOf(), 0), 0f)
        assertEquals("only count samples are read", 0f, meterLevel(shortArrayOf(0, Short.MAX_VALUE), 1), 0f)
    }

    @Test fun confirmKeepsTheExactLittleEndianAudio() {
        val source = FakeSource(listOf(shortArrayOf(0x1234, -2), shortArrayOf(1)))
        val recording = recordUntilWaiting(source)
        recording.stop(keepAudio = true)
        source.unblock.countDown()
        assertArrayEquals(byteArrayOf(0x34, 0x12, -2, -1, 1, 0), recording.awaitAudio(2000))
        assertNull("audio is handed over only once", recording.awaitAudio(2000))
        assertEquals(ALL_CALLS, source.calls)
        assertEquals(2, events.levels.get())
        events.assertNone()
    }

    @Test fun cancelDiscardsTheAudio() {
        val source = FakeSource(listOf(shortArrayOf(8)))
        val recording = recordUntilWaiting(source)
        recording.stop(keepAudio = false)
        recording.stop(keepAudio = true) // a late confirm can't bring it back
        source.unblock.countDown()
        assertNull(recording.awaitAudio(2000))
        assertEquals(ALL_CALLS, source.calls)
        events.assertNone()
    }

    @Test fun stopsItselfAtExactly120Seconds() {
        // 700 doesn't divide the limit evenly, so the last read has to be cut short.
        val source = FakeSource(listOf(ShortArray(700) { 5 }), repeatLast = true)
        val recording = Recording(1, { source }, events).also { it.start() }
        assertTrue(events.capReached.await(10, TimeUnit.SECONDS))
        val audio = recording.awaitAudio(2000)!!
        assertEquals(120 * 16_000 * 2, audio.size)
        assertEquals(5.toByte(), audio[audio.size - 2])
        assertEquals(ALL_CALLS, source.calls)
        assertEquals(1, events.caps.get())
        assertEquals(0, events.failures.get())
    }

    @Test fun aShorterCapForCompare() {
        val source = FakeSource(listOf(ShortArray(700) { 5 }), repeatLast = true)
        val recording = Recording(1, { source }, events, maxSeconds = 15).also { it.start() }
        assertTrue(events.capReached.await(10, TimeUnit.SECONDS))
        assertEquals(15 * 16_000 * 2, recording.awaitAudio(2000)!!.size)
    }

    @Test fun startErrorReleasesTheMic() {
        val source = FakeSource(failOn = "start")
        assertFails { source }
        assertEquals("release", source.calls.last())
        assertEquals(1, source.calls.count { it == "release" })
    }

    @Test fun readErrorReleasesTheMic() {
        val source = FakeSource(failOn = "read")
        assertFails { source }
        assertEquals(ALL_CALLS, source.calls)
    }

    @Test fun missingPermissionIsReported() = assertFails { throw SecurityException("no permission") }

    @Test fun readErrorAfterConfirmKeepsTheAudio() {
        val source = FakeSource(listOf(shortArrayOf(8)), failAfterUnblock = true)
        val recording = recordUntilWaiting(source)
        recording.stop(keepAudio = true)
        source.unblock.countDown()
        assertArrayEquals(byteArrayOf(8, 0), recording.awaitAudio(2000))
        assertEquals(ALL_CALLS, source.calls)
        events.assertNone()
    }

    @Test fun stopErrorKeepsTheAudioAndStillReleases() {
        val source = FakeSource(listOf(shortArrayOf(8)), failOn = "stop")
        val recording = recordUntilWaiting(source)
        recording.stop(keepAudio = true)
        source.unblock.countDown()
        assertArrayEquals(byteArrayOf(8, 0), recording.awaitAudio(2000))
        assertEquals(ALL_CALLS, source.calls)
        events.assertNone()
    }

    @Test fun stopWhileTheMicIsBeingCreatedReleasesIt() {
        val creating = CountDownLatch(1)
        val created = CountDownLatch(1)
        val source = FakeSource()
        val recording = Recording(1, { creating.countDown(); created.await(); source }, events)
        recording.start()
        assertTrue(creating.await(2, TimeUnit.SECONDS))
        recording.stop(keepAudio = false)
        created.countDown()
        assertNull(recording.awaitAudio(2000))
        assertEquals(listOf("release"), source.calls)
        events.assertNone()
    }

    @Test(timeout = 5000) fun awaitAudioGivesUpAndDropsTheAudio() {
        val source = FakeSource(listOf(shortArrayOf(8)))
        val recording = recordUntilWaiting(source)
        recording.stop(keepAudio = true)
        assertNull(recording.awaitAudio(0))
        source.unblock.countDown()
        assertNull(recording.awaitAudio(2000))
    }

    private fun recordUntilWaiting(source: FakeSource): Recording {
        val recording = Recording(1, { source }, events)
        recording.start()
        assertTrue(source.waiting.await(2, TimeUnit.SECONDS))
        return recording
    }

    private fun assertFails(factory: () -> PcmSource) {
        val recording = Recording(1, factory, events)
        recording.start()
        assertTrue(events.failed.await(2, TimeUnit.SECONDS))
        assertNull(recording.awaitAudio(2000))
        assertEquals(1, events.failures.get())
        assertEquals(0, events.caps.get())
    }

    private class Events : Recording.Listener {
        val levels = AtomicInteger()
        val caps = AtomicInteger()
        val failures = AtomicInteger()
        val capReached = CountDownLatch(1)
        val failed = CountDownLatch(1)
        override fun onLevel(sessionId: Long, level: Float) { levels.incrementAndGet() }
        override fun onCapReached(sessionId: Long) { caps.incrementAndGet(); capReached.countDown() }
        override fun onFailed(sessionId: Long) { failures.incrementAndGet(); failed.countDown() }
        fun assertNone() { assertEquals(0, caps.get()); assertEquals(0, failures.get()) }
    }
}
