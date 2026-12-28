package online.forked.wisprfree.dictation.tts

import online.forked.wisprfree.dictation.tts.TtsPreviewReport.FAILED
import online.forked.wisprfree.dictation.tts.TtsPreviewReport.HEARD
import online.forked.wisprfree.dictation.tts.TtsPreviewReport.PLAYING
import org.junit.Assert.assertEquals
import org.junit.Test

/** The app's side: commands can arrive in another order than the UI sent them. */
class TtsPreviewSlotTest {
    private val calls = mutableListOf<String>()
    private val answers = mutableListOf<String>()
    private val reports = mutableMapOf<Long, (TtsPreviewReport) -> Unit>()
    private var paused = false
    private val slot = TtsPreviewSlot(FakeLink(), isPaused = { paused })

    @Test fun answersWhenTheSoundBeginsAndWhenItEnds() {
        play(1)
        assertEquals(emptyList<String>(), answers)
        report(1, PLAYING)
        awaitEnd(1)
        assertEquals(listOf("1 STARTED"), answers)
        report(1, HEARD)
        assertEquals(listOf("1 STARTED", "1 ended ok=true"), answers)
        assertEquals("the connection rests until the next one", listOf("play 1 voice 7 1.5", "rest"), calls)
    }

    @Test fun theEndIsKnownAlsoWhenItCameBeforeTheQuestion() {
        play(1)
        report(1, PLAYING)
        report(1, HEARD)
        awaitEnd(1)
        play(2)
        report(2, PLAYING)
        report(2, FAILED)
        awaitEnd(2)
        assertEquals(listOf("1 STARTED", "1 ended ok=true", "2 STARTED", "2 ended ok=false"), answers)
    }

    @Test fun aPreviewOvertakenByItsStopOrAnotherOneNeverPlays() {
        slot.stop(2)
        play(1)
        play(4)
        play(3)
        assertEquals(listOf("1 OVERTAKEN", "3 OVERTAKEN"), answers)
        assertEquals(listOf("play 4 voice 7 1.5"), calls)
    }

    @Test fun aLateStopLeavesANewerPreviewAlone() {
        play(3)
        slot.stop(2)
        report(3, PLAYING)
        assertEquals(listOf("3 STARTED"), answers)
        assertEquals(listOf("play 3 voice 7 1.5"), calls)
        awaitEnd(3)
        slot.stop(4)
        assertEquals("3 ended ok=true", answers.last())
        assertEquals(listOf("stop", "rest"), calls.drop(1))
    }

    @Test fun anotherSpeakerEndsTheFirstAndItsLateReportsCountForNothing() {
        play(1)
        report(1, PLAYING)
        awaitEnd(1)
        play(2)
        report(1, FAILED)
        report(1, PLAYING)
        assertEquals(listOf("1 STARTED", "1 ended ok=true"), answers)
        report(2, PLAYING)
        assertEquals("2 STARTED", answers.last())
    }

    @Test fun aStopBeforeTheSoundAnswersThatItNeverBegan() {
        play(1)
        slot.stop(2)
        report(1, PLAYING)
        assertEquals(listOf("1 OVERTAKEN"), answers)
    }

    @Test fun aVoiceThatFailsOrCrashesItsProcessIsReported() {
        play(1)
        report(1, FAILED)
        assertEquals(listOf("1 FAILED"), answers)
    }

    @Test fun leavingTheAppEndsItAndNothingStartsWhilePaused() {
        play(1)
        report(1, PLAYING)
        awaitEnd(1)
        paused = true
        slot.leave()
        assertEquals("1 ended ok=true", answers.last())
        assertEquals("close", calls.last())
        play(2)
        assertEquals("2 OVERTAKEN", answers.last())
        assertEquals("close", calls.last())
        paused = false
        play(3)
        assertEquals("play 3 voice 7 1.5", calls.last())
    }

    private fun play(number: Long) = slot.play(number, "voice", 7, 1.5f) { answers += "$number $it" }
    private fun awaitEnd(number: Long) = slot.awaitEnd(number) { answers += "$number ended ok=$it" }
    private fun report(number: Long, report: TtsPreviewReport) = reports.getValue(number)(report)

    private inner class FakeLink : TtsPreviewLink {
        override fun play(number: Long, model: String, speaker: Int, speed: Float, report: (TtsPreviewReport) -> Unit) {
            calls += "play $number $model $speaker $speed"
            reports[number] = report
        }
        override fun stop() { calls += "stop" }
        override fun rest() { calls += "rest" }
        override fun close() { calls += "close" }
    }
}
