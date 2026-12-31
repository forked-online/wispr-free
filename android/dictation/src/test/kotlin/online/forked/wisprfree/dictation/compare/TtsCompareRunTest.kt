package online.forked.wisprfree.dictation.compare

import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread
import online.forked.wisprfree.core.TtsEngine
import online.forked.wisprfree.core.prepareTtsSentences
import online.forked.wisprfree.dictation.tts.AudioFocus
import online.forked.wisprfree.dictation.tts.RustSpeechSynthesizer
import online.forked.wisprfree.dictation.tts.SpeechPlayer
import online.forked.wisprfree.dictation.tts.SpeechSynthesizer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

private const val RATE = 1_000 // two bytes per millisecond

private fun measured() = measured(1, 2)

private fun measured(vararg pcm: Byte) =
    TtsCompareOutcome.Measured(900, 230, 1_200, 15_000, 219_000_000, RATE, pcm)

private val TtsCompareOutcome.pcm get() = (this as TtsCompareOutcome.Measured).pcm16.toList()

/** Stands in for the `:compare` process; [answers] decides what each voice does. */
private class FakeHelper(private val answers: (String, (TtsCompareOutcome) -> Unit) -> Unit) : TtsHelper {
    val events = CopyOnWriteArrayList<String>()
    val rooms = CopyOnWriteArrayList<Int>()
    override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
        rooms += room()
        events += "start $modelId"
        answers(modelId, answer)
        return AutoCloseable { events += "end $modelId" }
    }
}

class TtsCompareRunTest {
    private val lines = CopyOnWriteArrayList<String>()

    /** What the run handed over, by voice. */
    private val retained = mutableMapOf<String, TtsCompareOutcome.Measured>()

    private fun run(helper: TtsHelper, timeoutMillis: Long = 5_000, maxTotalBytes: Int = 1_000) =
        TtsCompareRun(helper, { true }, { id, sample -> retained[id] = sample }, lines::add, timeoutMillis, maxTotalBytes)

    @Test fun runsEachVoiceInOrderAndEndsItsHelperBeforeTheNextStarts() {
        val helper = FakeHelper { _, answer -> answer(measured()) }
        val rows = run(helper).run(listOf("b", "a"))
        assertEquals(listOf("start b", "end b", "start a", "end a"), helper.events)
        assertEquals(listOf("b", "a"), rows.map { it.modelId })
        val outcome = rows[0].outcome as TtsCompareOutcome.Measured
        assertEquals(listOf(900L, 230L, 1_200L, 15_000L), listOf(outcome.loadMs, outcome.ttfaMs, outcome.synthMs, outcome.audioMs))
        assertEquals(219_000_000L, outcome.peakBytes)
        assertEquals(RATE, outcome.sampleRate)
    }

    @Test fun aFailingVoiceFailsOnlyItsOwnRow() {
        val rows = run(FakeHelper { id, answer ->
            when (id) {
                "dies" -> answer(TtsCompareOutcome.Failed)
                "throws" -> error("binding failed")
                else -> answer(measured())
            }
        }).run(listOf("dies", "throws", "fine"))
        assertEquals(TtsCompareOutcome.Failed, rows[0].outcome)
        assertEquals(TtsCompareOutcome.Failed, rows[1].outcome)
        assertTrue(rows[2].outcome is TtsCompareOutcome.Measured)
        assertEquals(setOf("fine"), retained.keys)
        assertEquals(listOf<Byte>(1, 2), retained.getValue("fine").pcm)
        assertEquals("the rows hold numbers only", emptyList<Byte>(), rows[2].outcome.pcm)
    }

    @Test fun aVoiceThatTakesTooLongFailsAndItsLateSampleIsWiped() {
        lateinit var late: (TtsCompareOutcome) -> Unit
        val helper = FakeHelper { id, answer -> if (id == "slow") late = answer else answer(measured()) }
        val rows = run(helper, timeoutMillis = 30).run(listOf("slow", "fine"))
        assertEquals(TtsCompareOutcome.Failed, rows[0].outcome)
        assertTrue(rows[1].outcome is TtsCompareOutcome.Measured)
        assertEquals(listOf("start slow", "end slow", "start fine", "end fine"), helper.events)
        val sample = measured()
        late(sample)
        assertEquals(listOf<Byte>(0, 0), sample.pcm)
    }

    @Test fun cancelEndsTheVoiceInProgressAndSkipsTheRest() {
        lateinit var compare: TtsCompareRun
        val helper = FakeHelper { id, answer ->
            if (id == "first") answer(measured()) else thread { compare.cancel() } // never answers
        }
        compare = run(helper)
        val rows = compare.run(listOf("first", "second", "third"))
        assertEquals(listOf("start first", "end first", "start second", "end second"), helper.events)
        assertTrue(rows[0].outcome is TtsCompareOutcome.Measured)
        assertEquals(listOf(TtsCompareOutcome.Skipped, TtsCompareOutcome.Skipped), rows.drop(1).map { it.outcome })
    }

    @Test fun cancelBeforeTheStartRunsNothing() {
        val helper = FakeHelper { _, _ -> error("must not run") }
        val rows = run(helper).apply { cancel() }.run(listOf("a"))
        assertEquals(listOf(TtsCompareOutcome.Skipped), rows.map { it.outcome })
        assertTrue(helper.events.isEmpty())
    }

    @Test fun aHelperThatCannotBeEndedDoesNotLoseTheResults() {
        val helper = object : TtsHelper {
            override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
                answer(measured())
                return AutoCloseable { error("unbind failed") }
            }
        }
        val rows = run(helper).run(listOf("a", "b"))
        assertTrue(rows.all { it.outcome is TtsCompareOutcome.Measured })
        assertEquals(2, lines.count { "IllegalStateException" in it })
    }

    @Test fun aRepeatedVoiceRunsOnce() {
        val helper = FakeHelper { _, answer -> answer(measured()) }
        assertEquals(listOf("a", "b"), run(helper).run(listOf("a", "b", "a")).map { it.modelId })
        assertEquals(listOf("start a", "end a", "start b", "end b"), helper.events)
    }

    @Test fun samplesPastTheTotalAreNotKeptButTheirNumbersAre() {
        val tooBig = measured(1, 2, 3, 4)
        val helper = FakeHelper { id, answer ->
            answer(if (id == "big") tooBig else if (id == "silent") measured() else measured(1, 2))
        }
        val rows = run(helper, maxTotalBytes = 5).run(listOf("a", "big", "silent", "b", "c"))
        // Each helper is told the room before it copies anything.
        assertEquals(listOf(5, 3, 3, 1, 1), helper.rooms)
        assertEquals(mapOf("a" to 2, "silent" to 2), retained.mapValues { it.value.pcm16.size })
        assertTrue(rows.all { (it.outcome as TtsCompareOutcome.Measured).synthMs == 1_200L })
        assertEquals("one that came anyway is wiped", listOf<Byte>(0, 0, 0, 0), tooBig.pcm)
    }

    @Test fun logsHoldNumbersButNoSample() {
        run(FakeHelper { _, answer -> answer(measured(77, 88)) }).run(listOf("a"))
        assertTrue(lines.single(), "synthMs=1200" in lines.single())
        assertTrue(lines.single(), "77" !in lines.single())
    }
}

/** Says [chunks] one after the other; [clock] moves on with every step, as time would. */
private class FakeVoice(private val clock: LongArray, private vararg val chunks: ByteArray) : SpeechSynthesizer {
    override val modelId = "fake"
    override val sampleRate = RATE
    override val numSpeakers = 3
    val asked = mutableListOf<Triple<String, Float, Int>>()
    var closed = 0
    override fun synthesizePcm16(text: String, speed: Float, sid: Int): ByteArray {
        asked += Triple(text, speed, sid)
        clock[0] += 100_000_000L
        return chunks[asked.size - 1]
    }
    override fun close() { closed++ }
}

class MeasureVoiceTest {
    private val clock = longArrayOf(0)

    private fun measure(voice: FakeVoice, speaker: Int = 0, maxBytes: Int = 1_000) = measureVoice(
        load = { clock[0] += 700_000_000L; voice },
        sentences = listOf("One.", "Two.", "Three."),
        speaker = speaker,
        maxBytes = maxBytes,
        nanos = { clock[0] },
    )

    @Test fun timesLoadingTheFirstAudioAndAllOfIt() {
        val chunks = arrayOf(ByteArray(0), byteArrayOf(1, 2, 3, 4), byteArrayOf(5, 6))
        val voice = FakeVoice(clock, *chunks)
        val speech = measure(voice, speaker = 2)
        assertEquals(700, speech.loadMs)
        assertEquals("the first sentence made no sound", 200, speech.ttfaMs)
        assertEquals(300, speech.synthMs)
        assertEquals(3, speech.audioMs)
        assertEquals(RATE, speech.sampleRate)
        assertArrayEquals(byteArrayOf(1, 2, 3, 4, 5, 6), speech.pcm16)
        assertEquals(listOf("One.", "Two.", "Three.").map { Triple(it, 1f, 2) }, voice.asked)
        assertEquals(1, voice.closed)
        assertTrue("the pieces are wiped", chunks.all { piece -> piece.all { it == 0.toByte() } })
    }

    @Test fun theSampleIsCappedButTheLengthCountsAllOfIt() {
        val speech = measure(FakeVoice(clock, ByteArray(400) { 1 }, ByteArray(400) { 2 }, ByteArray(400) { 3 }), maxBytes = 601)
        assertEquals("whole frames only", 600, speech.pcm16.size)
        assertEquals(600, speech.audioMs)
        assertEquals(2.toByte(), speech.pcm16.last())
    }

    @Test fun aSpeakerTheVoiceDoesNotHaveBecomesTheFirst() {
        for (speaker in listOf(3, -1)) {
            val voice = FakeVoice(clock, byteArrayOf(1, 2), byteArrayOf(1, 2), byteArrayOf(1, 2))
            measure(voice, speaker)
            assertTrue(voice.asked.all { it.third == 0 })
        }
    }

    @Test fun aSilentVoiceIsAFailureAndIsStillClosed() {
        val voice = FakeVoice(clock, ByteArray(0), ByteArray(0), ByteArray(0))
        assertThrows(IllegalStateException::class.java) { measure(voice) }
        assertEquals(1, voice.closed)
    }

    @Test fun theSampleTextIsAlreadyClean() {
        val sentences = prepareTtsSentences(TTS_SAMPLE_TEXT, true)
        assertTrue(sentences.size >= 3)
        assertEquals(TTS_SAMPLE_TEXT, sentences.joinToString(" "))
    }

    /** Runs only with `WISPR_TTS_ROOT=<models root>` and `WISPR_TTS_IDS=<id>,<id>`. */
    @Test fun realVoicesSpeakTheSample() {
        val root = System.getenv("WISPR_TTS_ROOT")
        val ids = System.getenv("WISPR_TTS_IDS")
        assumeTrue(root != null && ids != null)
        for (id in ids!!.split(",")) {
            val speech = measureVoice({ RustSpeechSynthesizer(TtsEngine.loadModel(root!!, id)) }, prepareTtsSentences(TTS_SAMPLE_TEXT, true), 0)
            println("$id $speech")
            assertTrue("about 15 s", speech.audioMs in 11_000..21_000)
            assertTrue(speech.ttfaMs in 1..speech.synthMs)
            assertTrue(speech.pcm16.any { it != 0.toByte() })
        }
    }
}

class TtsSampleStoreTest {
    private val player = FakePlayer()
    private val focus = FakeFocus()
    private var paused = false
    private val store = TtsSampleStore(player, focus) { paused }
    private val results = mutableListOf<String>()

    private class FakePlayer : SpeechPlayer {
        val played = mutableListOf<ByteArray>()
        var done: ((Boolean) -> Unit)? = null
        var stops = 0
        override fun play(pcm16: ByteArray, sampleRate: Int, done: (Boolean) -> Unit) {
            assertEquals(RATE, sampleRate)
            played += pcm16
            this.done = done
        }
        override fun stop() { stops++ }
        override fun pause() = Unit
        override fun resume() = Unit
        override fun duck(on: Boolean) = Unit
        override fun shutdown() = Unit
    }

    private class FakeFocus : AudioFocus {
        var granted = true
        var held = false
        override fun request() = granted.also { held = it }
        override fun abandon() { held = false }
    }

    private fun play(id: String) = store.play(id) { results += "$id $it" }

    private fun filled(vararg samples: Pair<String, TtsCompareOutcome.Measured>) {
        val run = store.begin()
        samples.forEach { (id, sample) -> store.keep(run, id, sample) }
    }

    @Test fun playsACopyAndSaysWhenItWasHeard() {
        val sample = measured(1, 2)
        filled("a" to sample)
        play("a")
        assertTrue(focus.held)
        assertNotSame("the player wipes what it gets", sample.pcm16, player.played.single())
        assertEquals(listOf<Byte>(1, 2), player.played.single().toList())
        assertTrue(results.isEmpty())
        player.done!!(true)
        assertEquals(listOf("a HEARD"), results)
        assertTrue("the output is freed", player.stops > 0 && !focus.held)
        play("a")
        player.done!!(false)
        assertEquals(listOf("a HEARD", "a FAILED"), results)
    }

    @Test fun anotherSampleCutsTheOneThatPlays() {
        filled("a" to measured(1, 1), "b" to measured(2, 2))
        play("a")
        val first = player.done!!
        play("b")
        assertEquals(listOf("a HEARD"), results)
        first(false) // too late to count
        assertEquals(listOf("a HEARD"), results)
        assertTrue(focus.held)
    }

    @Test fun silenceKeepsTheSamplesAndStopWipesThem() {
        val sample = measured(1, 2)
        filled("a" to sample)
        play("a")
        store.silence()
        assertEquals(listOf("a HEARD"), results)
        play("a")
        store.stop()
        assertEquals(listOf("a HEARD", "a HEARD"), results)
        assertEquals(listOf<Byte>(0, 0), sample.pcm)
        play("a")
        assertEquals("nothing left to play", "a GONE", results.last())
        assertEquals(2, player.played.size)
    }

    @Test fun aNewRunWipesTheOldSamplesAndAnOldRunCannotAddAny() {
        val old = measured(1, 2)
        filled("a" to old)
        val first = store.begin()
        assertEquals(listOf<Byte>(0, 0), old.pcm)
        val second = store.begin()
        val stale = measured(3, 4)
        store.keep(first, "a", stale)
        assertEquals(listOf<Byte>(0, 0), stale.pcm)
        val fresh = measured(5, 6)
        store.keep(second, "a", fresh)
        assertEquals(listOf<Byte>(5, 6), fresh.pcm)
    }

    /** Cancel, pausing the app and leaving the screen all end in [TtsSampleStore.stop]. */
    @Test fun stoppingWipesTheSamplesAndThoseOfARunThatIsNotDone() {
        val kept = measured(1, 2)
        filled("a" to kept)
        store.stop()
        assertEquals(listOf<Byte>(0, 0), kept.pcm)

        val running = store.begin()
        assertTrue(store.wants(running))
        store.stop()
        assertFalse(store.wants(running))
        val late = measured(3, 4)
        store.keep(running, "a", late)
        assertEquals(emptySet<String>(), store.playable(running))
        assertEquals(listOf<Byte>(0, 0), late.pcm)
        play("a")
        assertEquals(listOf("a GONE"), results)
    }

    @Test fun saysWhichSamplesCanBePlayed() {
        val run = store.begin()
        store.keep(run, "a", measured())
        assertEquals(setOf("a"), store.playable(run))
        play("no room")
        assertEquals(listOf("no room GONE"), results)
        store.begin()
        assertEquals("another run's samples are not its own", emptySet<String>(), store.playable(run))
    }

    /** As SystemPlugin joins the two; pausing the app calls [TtsSampleStore.stop]. */
    @Test fun pausingDuringASecondVoiceWipesTheFirstAtOnceAndCopiesNoMore() {
        val number = store.begin()
        val first = measured(1, 2)
        var copies = 0
        val helper = object : TtsHelper {
            override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
                if (modelId == "a") {
                    answer(first)
                } else {
                    if (modelId == "b") {
                        assertEquals("handed over while the run goes on", setOf("a"), store.playable(number))
                        store.stop()
                        assertEquals("wiped at once", listOf<Byte>(0, 0), first.pcm)
                    }
                    // Like the real helper's answer: copied only when there is room by then.
                    answer(if (room() >= 2) measured().also { copies++ } else measured(*byteArrayOf()))
                }
                return AutoCloseable {}
            }
        }
        val rows = TtsCompareRun(helper, { store.wants(number) }, { id, sample -> store.keep(number, id, sample) })
            .run(listOf("a", "b", "c"))
        assertEquals(0, copies)
        assertEquals(listOf(1_200L, 1_200L, 1_200L), rows.map { (it.outcome as TtsCompareOutcome.Measured).synthMs })
        assertEquals(emptySet<String>(), store.playable(number))
    }

    @Test fun aSampleCopiedJustBeforeThePauseIsWipedWhenItIsHandedOver() {
        val number = store.begin()
        val sample = measured(1, 2)
        val helper = object : TtsHelper {
            override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
                answer(sample)
                store.stop()
                return AutoCloseable { assertEquals("before the wait for the helper's end", listOf<Byte>(0, 0), sample.pcm) }
            }
        }
        val rows = TtsCompareRun(helper, { store.wants(number) }, { id, it -> store.keep(number, id, it) }).run(listOf("a"))
        assertTrue(rows.single().outcome is TtsCompareOutcome.Measured)
        assertEquals(listOf<Byte>(0, 0), sample.pcm)
    }

    /** The app can be left before a run reaches the phone; no pause follows that would wipe its samples. */
    @Test fun aRunThatBeginsWhilePausedKeepsNoSampleEvenAfterTheAppIsBack() {
        paused = true
        val number = store.begin()
        val rooms = mutableListOf<Int>()
        val samples = mutableListOf<TtsCompareOutcome.Measured>()
        val helper = object : TtsHelper {
            override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
                if (modelId == "b") paused = false
                rooms += room()
                answer(measured(1, 2).also { samples += it })
                return AutoCloseable {}
            }
        }
        TtsCompareRun(helper, { store.wants(number) }, { id, sample -> store.keep(number, id, sample) }).run(listOf("a", "b"))
        assertEquals(listOf(0, 0), rooms)
        samples.forEach { assertEquals(listOf<Byte>(0, 0), it.pcm) }
        assertEquals(emptySet<String>(), store.playable(number))

        val next = store.begin()
        store.keep(next, "a", measured(3, 4))
        assertEquals("the next run has samples again", setOf("a"), store.playable(next))
    }

    @Test fun nothingIsKeptWhilePaused() {
        val number = store.begin()
        paused = true
        assertFalse(store.wants(number))
        val sample = measured(1, 2)
        store.keep(number, "a", sample)
        assertEquals(listOf<Byte>(0, 0), sample.pcm)
    }

    @Test fun aRefusedOutputPlaysNothing() {
        filled("a" to measured())
        focus.granted = false
        play("a")
        assertEquals(listOf("a FAILED"), results)
        assertTrue(player.played.isEmpty())
    }
}
