package online.forked.wisprfree.dictation.tts

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.core.BindException
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TtsEngineHolderTest {
    private val events = CopyOnWriteArrayList<String>()
    private val lines = CopyOnWriteArrayList<String>()
    @Volatile private var active: String? = "v1"
    @Volatile private var onLoad: () -> Unit = {}
    @Volatile private var onSynthesize: () -> ByteArray = { byteArrayOf(1, 2) }
    @Volatile private var onClose: () -> Unit = {}
    private val released = LinkedBlockingQueue<Unit>()
    private val scheduler = FakeTtsScheduler()
    private val holder = TtsEngineHolder(
        TtsSource({ active }, ::load), { it.run() }, { released += Unit }, lines::add, scheduler,
    )

    @After fun tearDown() = holder.shutdown()

    @Test fun loadsOnceAndReturnsTheAudioWithItsVoice() {
        val audio = synthesize() as SynthesisResult.Audio
        assertArrayEquals(byteArrayOf(1, 2), audio.pcm16)
        assertEquals("v1", audio.modelId)
        assertEquals(24_000, audio.sampleRate)
        assertEquals(10, audio.numSpeakers)
        synthesize()
        assertEquals(listOf("load v1", "speak 1.5 sid=3", "speak 1.5 sid=3"), events)
    }

    @Test fun closesTheOldVoiceBeforeLoadingTheNewOneAndUsesItsSpeaker() {
        synthesize()
        active = "v2"
        assertEquals("v2", (synthesize() as SynthesisResult.Audio).modelId)
        assertEquals(listOf("load v1", "speak 1.5 sid=3", "close v1", "load v2", "speak 1.5 sid=0"), events)
    }

    @Test fun releasesTenSecondsAfterUseAndTellsTheOwner() {
        synthesize()
        holder.releaseAfterUse()
        settle()
        scheduler.advanceBy(9_999)
        settle()
        assertFalse("close v1" in events)
        assertNull(released.poll())
        scheduler.advanceBy(1)
        assertTrue(released.poll(2, TimeUnit.SECONDS) != null)
        assertEquals("close v1", events.last())
    }

    /** A sentence can play for longer than the idle time; only [TtsEngineHolder.releaseAfterUse] starts it. */
    @Test fun keepsTheVoiceWhilePlaybackGoesOn() {
        synthesize()
        scheduler.advanceBy(60_000)
        settle()
        assertFalse("close v1" in events)
    }

    @Test fun speakingAgainCancelsThePendingRelease() {
        synthesize()
        holder.releaseAfterUse()
        settle()
        scheduler.advanceBy(9_000)
        synthesize()
        scheduler.advanceBy(60_000)
        settle()
        assertFalse("close v1" in events)
        assertNull(released.poll())
    }

    @Test fun droppedWorkNeitherLoadsNorCancelsTheRelease() {
        synthesize()
        holder.releaseAfterUse()
        val results = LinkedBlockingQueue<SynthesisResult>()
        holder.synthesize("hi", 1f, { 0 }, { false }) { results += it }
        settle()
        assertNull(results.poll())
        scheduler.advanceBy(10_000)
        assertTrue(released.poll(2, TimeUnit.SECONDS) != null)
        assertEquals("close v1", events.last())
    }

    @Test fun trimMemoryFreesAtOnceAndTheNextSentenceReloads() {
        synthesize()
        holder.trimMemory()
        synthesize()
        assertEquals(listOf("load v1", "close v1", "load v1"), events.filterNot { it.startsWith("speak") })
    }

    @Test fun noVoiceFreesTheLoadedOne() {
        synthesize()
        active = null
        assertEquals(SynthesisResult.NoModel, synthesize())
        assertEquals("close v1", events.last())
        active = "v1"
        onLoad = { throw BindException.ModelNotInstalled() }
        assertEquals(SynthesisResult.NoModel, synthesize())
    }

    @Test fun failuresAreReportedAndDoNotStopTheWorker() {
        onLoad = { error("load") }
        assertTrue(synthesize() is SynthesisResult.Failed)
        onLoad = {}
        onSynthesize = { error("said secret text") }
        assertTrue(synthesize() is SynthesisResult.Failed)
        onSynthesize = { byteArrayOf(1, 2) }
        assertTrue(synthesize() is SynthesisResult.Audio)
        assertFalse(lines.any { "secret" in it })
    }

    @Test fun shutdownDropsTheLateResultAndClosesTheVoice() {
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val closed = CountDownLatch(1)
        val results = LinkedBlockingQueue<SynthesisResult>()
        onSynthesize = { started.countDown(); finish.await(); ByteArray(2) }
        onClose = { closed.countDown() }
        holder.synthesize("hi", 1f, { 0 }, { true }) { results += it }
        assertTrue(started.await(2, TimeUnit.SECONDS))
        holder.shutdown()
        finish.countDown()
        assertTrue(closed.await(2, TimeUnit.SECONDS))
        assertNull(results.poll())
        holder.synthesize("hi", 1f, { 0 }, { true }) { results += it }
        assertNull(results.poll(50, TimeUnit.MILLISECONDS))
    }

    @Test fun aPreviewLoadsTheVoiceItNamesAndReadingGoesBackToTheActiveOne() {
        synthesize()
        assertEquals("v2", (synthesize(model = "v2") as SynthesisResult.Audio).modelId)
        synthesize(model = "v2")
        assertEquals("v1", (synthesize() as SynthesisResult.Audio).modelId)
        assertEquals(
            listOf("load v1", "close v1", "load v2", "close v2", "load v1"),
            events.filterNot { it.startsWith("speak") },
        )
    }

    @Test fun aPreviewNeedsNoActiveVoice() {
        active = null
        assertEquals("v2", (synthesize(model = "v2") as SynthesisResult.Audio).modelId)
    }

    @Test fun neverPrintsAudioOrText() {
        assertEquals("Audio(bytes=2)", SynthesisResult.Audio(byteArrayOf(7, 7), 24_000, "v1", 1).toString())
        assertEquals("Failed(IllegalStateException)", SynthesisResult.Failed(IllegalStateException("secret")).toString())
        synthesize()
        assertFalse(lines.any { "hello" in it })
    }

    private fun synthesize(model: String? = null): SynthesisResult {
        val results = LinkedBlockingQueue<SynthesisResult>()
        holder.synthesize("hello", 1.5f, { if (it == "v1") 3 else 0 }, { true }, model) { results += it }
        return checkNotNull(results.poll(2, TimeUnit.SECONDS)) { "no result" }
    }

    /** Waits until the worker has done everything asked of it so far. */
    private fun settle() {
        val done = CountDownLatch(1)
        holder.synthesize("", 1f, { 0 }, { done.countDown(); false }) {}
        assertTrue(done.await(2, TimeUnit.SECONDS))
    }

    private fun load(id: String): SpeechSynthesizer {
        onLoad()
        events += "load $id"
        return object : SpeechSynthesizer {
            override val modelId = id
            override val sampleRate = 24_000
            override val numSpeakers = 10
            override fun synthesizePcm16(text: String, speed: Float, sid: Int): ByteArray {
                events += "speak $speed sid=$sid"
                return onSynthesize()
            }
            override fun close() { events += "close $id"; onClose() }
        }
    }
}
