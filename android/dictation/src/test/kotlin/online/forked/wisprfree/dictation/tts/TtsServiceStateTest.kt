package online.forked.wisprfree.dictation.tts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class TtsServiceStateTest {
    private val calls = mutableListOf<String>()
    private val lines = mutableListOf<String>()
    private val failing = mutableSetOf<String>()
    private val service = TtsServiceState(FakeDevice(), lines::add)
    private val speaking = TtsState.Speaking("v", "Voice", 0, 1, 0, 1f, 0, 1, true)

    @Test fun readingAndPausingSwitchTheDevice() {
        service.show(speaking)
        assertEquals(listOf("register", "acquire", "session", "sheet"), took())
        service.foreground = true
        service.show(speaking.copy(sentenceIndex = 1))
        assertEquals("registered once", listOf("acquire", "session", "notification", "sheet"), took())
        service.show(TtsState.Paused(speaking, resumesByItself = true))
        assertEquals(listOf("release", "session", "notification", "sheet"), took())
        service.show(TtsState.Paused(speaking))
        assertEquals(listOf("unregister", "release", "session", "notification", "sheet"), took())
        service.finish()
        assertEquals(listOf("leave", "stop"), took())
        service.finish()
        assertEquals("not in the foreground any more", listOf("stop"), took())
        assertEquals(emptyList<String>(), lines)
    }

    @Test fun aThrowingUnregisterStillReleasesAndUpdatesEverything() {
        for (rest in listOf(TtsState.Paused(speaking), TtsState.Idle)) {
            service.foreground = true
            service.show(speaking)
            took()
            failing += "unregister"
            service.show(rest)
            assertEquals(listOf("unregister", "release", "session", "notification", "sheet"), took())
            service.finish()
            assertEquals(listOf("leave", "stop"), took())
            failing.clear()
        }
        assertEquals(List(2) { "clean up error=IllegalArgumentException" }, lines)
    }

    @Test fun noFailingStepHoldsUpTheOthers() {
        val all = listOf("unregister", "release", "session", "notification", "sheet", "leave", "stop")
        for (step in all) {
            service.foreground = true
            service.show(speaking)
            took()
            failing += step
            service.show(TtsState.Idle)
            service.finish()
            assertEquals("$step fails", all, took())
            assertFalse(service.foreground)
            failing.clear()
        }
        assertEquals("only the kind of error is logged", all.map { "clean up error=IllegalArgumentException" }, lines)
    }

    @Test fun aFailedRegistrationIsTriedAgain() {
        failing += "register"
        service.show(speaking)
        assertEquals(listOf("register", "acquire", "session", "sheet"), took())
        failing.clear()
        service.show(speaking.copy(sentenceIndex = 1))
        assertEquals(listOf("register", "acquire", "session", "sheet"), took())
    }

    @Test fun shutdownReleasesTheWakeLockEvenWhenUnregisterThrows() {
        service.show(speaking)
        took()
        failing += "unregister"
        service.shutdown()
        assertEquals(listOf("unregister", "release"), took())
    }

    private fun took() = calls.toList().also { calls.clear() }

    private inner class FakeDevice : TtsServiceState.Device {
        private fun call(name: String) {
            calls += name
            require(name !in failing) { "secret" }
        }

        override fun registerNoiseReceiver() = call("register")
        override fun unregisterNoiseReceiver() = call("unregister")
        override fun acquireWakeLock() = call("acquire")
        override fun releaseWakeLock() = call("release")
        override fun updateSession(state: TtsState) = call("session")
        override fun updateNotification(state: TtsState) = call("notification")
        override fun updateSheet(state: TtsState) = call("sheet")
        override fun leaveForeground() = call("leave")
        override fun stopService() = call("stop")
    }
}
