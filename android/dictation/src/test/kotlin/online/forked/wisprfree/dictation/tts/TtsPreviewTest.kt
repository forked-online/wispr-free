package online.forked.wisprfree.dictation.tts

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.dictation.tts.TtsPreviewReport.FAILED
import online.forked.wisprfree.dictation.tts.TtsPreviewReport.HEARD
import online.forked.wisprfree.dictation.tts.TtsPreviewReport.PLAYING
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The `:tts` side. The fake voice's audio says what was asked of it. */
class TtsPreviewTest {
    private val main = MainQueue()
    private val scheduler = FakeTtsScheduler()
    private val loads = CopyOnWriteArrayList<String>()
    private val closes = CopyOnWriteArrayList<String>()
    private val lines = CopyOnWriteArrayList<String>()
    @Volatile private var onSynthesize: (Int) -> ByteArray = { sid -> "sid=$sid".toByteArray() }
    private val holder = TtsEngineHolder(TtsSource({ "active" }, ::load), main, {}, lines::add, scheduler)
    private val player = FakePlayer()
    private val focus = FakeFocus()
    private val reading = FakeReading()
    private val preview = TtsPreview(holder, player, focus, reading) { "the sample" }
    private val reports = mutableListOf<Pair<Int, TtsPreviewReport>>()

    @After fun tearDown() = holder.shutdown()

    @Test fun speaksTheSampleAndTellsWhenItBeginsAndEnds() {
        play(3)
        assertTrue("before anything can sound", reading.paused)
        main.runUntil("sound") { player.now != null }
        assertEquals("sid=3", player.now)
        assertEquals(listOf(3 to PLAYING), reports)
        assertEquals(listOf("voice"), loads)
        player.finish()
        assertEquals(listOf(3 to PLAYING, 3 to HEARD), reports)
        assertFalse(focus.held)
        assertFalse(lines.any { "sample" in it })
    }

    @Test fun theVoiceStaysForTheNextSpeakerAndGoesAfterTenIdleSeconds() {
        heard(1)
        settle()
        scheduler.advanceBy(9_000)
        heard(2)
        settle()
        scheduler.advanceBy(9_999)
        settle()
        assertEquals(listOf("voice"), loads)
        assertTrue(closes.isEmpty())
        scheduler.advanceBy(1)
        settle()
        assertEquals(listOf("voice"), closes)
    }

    @Test fun anotherSpeakerReplacesTheOneBeingPreparedOrPlayed() {
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        onSynthesize = { sid -> if (sid == 1) { started.countDown(); finish.await() }; "sid=$sid".toByteArray() }
        play(1)
        assertTrue(started.await(2, TimeUnit.SECONDS))
        play(2)
        finish.countDown()
        main.runUntil("speaker 2") { player.now == "sid=2" }
        play(3)
        assertEquals("silent at once", null, player.now)
        main.runUntil("speaker 3") { player.now == "sid=3" }
        assertEquals(listOf(1 to HEARD, 2 to PLAYING, 2 to HEARD, 3 to PLAYING), reports)
    }

    @Test fun stopIsSilentAtOnceAndDropsWhatIsBeingPrepared() {
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        onSynthesize = { started.countDown(); finish.await(); ByteArray(2) }
        play(1)
        assertTrue(started.await(2, TimeUnit.SECONDS))
        preview.stop()
        assertFalse(focus.held)
        finish.countDown()
        settle()
        assertEquals(null, player.now)
        assertEquals(listOf(1 to HEARD), reports)
        preview.stop()
        assertEquals("nothing to stop", 1, reports.size)
    }

    @Test fun saysWhenTheVoiceTheSoundOrTheFocusFails() {
        onSynthesize = { error("broken") }
        play(1)
        main.runUntil("failure") { reports.isNotEmpty() }
        onSynthesize = { ByteArray(0) }
        play(2)
        main.runUntil("no sound") { reports.size == 2 }
        onSynthesize = { sid -> "sid=$sid".toByteArray() }
        play(3)
        main.runUntil("sound") { player.now != null }
        player.finish(ok = false)
        focus.granted = false
        play(4)
        assertEquals(listOf(1 to FAILED, 2 to FAILED, 3 to PLAYING, 3 to FAILED, 4 to FAILED), reports)
        assertFalse(focus.held)
        focus.granted = true
        heard(5)
    }

    /** Reading ends a preview; the voice it needs must not go away under it. */
    @Test fun readingKeepsTheVoice() {
        play(1)
        main.runUntil("sound") { player.now != null }
        reading.isReading = true
        preview.stop()
        settle()
        scheduler.advanceBy(60_000)
        settle()
        assertTrue(closes.isEmpty())
    }

    private fun play(speaker: Int) = preview.play("voice", speaker, 1.25f) { reports += speaker to it }

    private fun heard(speaker: Int) {
        play(speaker)
        main.runUntil("speaker $speaker") { player.now == "sid=$speaker" }
        player.finish()
    }

    private fun settle() {
        val done = CountDownLatch(1)
        holder.synthesize("", 1f, { 0 }, { done.countDown(); false }) {}
        assertTrue(done.await(2, TimeUnit.SECONDS))
        main.runPending()
    }

    private fun load(id: String): SpeechSynthesizer {
        loads += id
        return object : SpeechSynthesizer {
            override val modelId = id
            override val sampleRate = 24_000
            override val numSpeakers = 10
            override fun synthesizePcm16(text: String, speed: Float, sid: Int): ByteArray {
                check(text == "the sample" && speed == 1.25f)
                return onSynthesize(sid)
            }
            override fun close() { closes += id }
        }
    }

    private class FakeReading : TtsPreview.Reading {
        override var isReading = false
        var paused = false
        override fun pause() { paused = true }
    }

    private class FakeFocus : AudioFocus {
        var granted = true
        var held = false
        override fun request() = granted.also { held = it }
        override fun abandon() { held = false }
    }

    private class FakePlayer : SpeechPlayer {
        var now: String? = null
        private var done: ((Boolean) -> Unit)? = null
        override fun play(pcm16: ByteArray, sampleRate: Int, done: (Boolean) -> Unit) {
            check(now == null) { "two samples at once" }
            now = String(pcm16)
            this.done = done
        }
        override fun pause() = Unit
        override fun resume() = Unit
        override fun stop() { now = null; done = null }
        override fun duck(on: Boolean) = Unit
        override fun shutdown() = stop()
        fun finish(ok: Boolean = true) {
            val report = done!!
            now = null
            done = null
            report(ok)
        }
    }
}
