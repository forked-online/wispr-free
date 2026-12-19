package online.forked.wisprfree.dictation.session

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class SessionMachineTest {
    @Test
    fun recordingConfirmsAndCancelsWithOneMicRelease() {
        val focused = reduce(SessionState(), Event.FieldFocused(4L)).state
        val recording = reduce(focused, Event.Tap).state
        assertEquals(listOf(Effect.StopMic(1L, true), Effect.Transcribe(1L)), reduce(recording, Event.Confirm).effects)
        assertEquals(listOf(Effect.StopMic(1L, false)), reduce(recording, Event.Cancel).effects)
        assertEquals(listOf(Effect.StopMic(1L, true), Effect.Transcribe(1L)), reduce(recording, Event.CapReached(1L)).effects)
    }

    @Test
    fun insertionFallbackAndTimeouts() {
        var state = reduce(SessionState(), Event.FieldFocused(4L)).state
        state = reduce(state, Event.Tap).state
        state = reduce(state, Event.Confirm).state
        state = reduce(state, Event.Transcribed(1L, "hello")).state
        assertEquals(listOf(Effect.ScheduleTimeout(1L, 900L)), reduce(state, Event.InsertSucceeded(1L)).effects)
        assertEquals(listOf(Effect.CopyToClipboard("hello"), Effect.ScheduleTimeout(1L, 60_000L)),
            reduce(state, Event.InsertFailed(1L, "hello", InsertProblem.FIELD_CHANGED)).effects)
    }

    @Test
    fun withoutATranscriptANoticeIsShownAndTheBubbleReturns() {
        val transcribing = transcribing()
        for ((event, notice) in listOf(
            Event.NothingHeard(1L) to NoticeKind.NOTHING_HEARD,
            Event.TranscriptionFailed(1L) to NoticeKind.TRANSCRIPTION_FAILED,
        )) {
            val result = reduce(transcribing, event)
            assertEquals(transcribing.copy(phase = Phase.Ready), result.state)
            assertEquals(listOf(Effect.Notice(notice)), result.effects)
        }
    }

    @Test
    fun aRepeatedTranscriptIsInsertedOnlyOnce() {
        val first = reduce(transcribing(), Event.Transcribed(1L, "hello"))
        assertEquals(Phase.Inserting(1L), first.state.phase)
        assertEquals(listOf(Effect.Insert(1L, "hello")), first.effects)
        assertEquals(Transition(first.state, emptyList()), reduce(first.state, Event.Transcribed(1L, "hello")))
    }

    @Test fun holdOpensChoicesAndGenerateAndPolishRequestRewriteAfterTranscription() {
        for (mode in listOf(RewriteMode.Generate, RewriteMode.Polish)) {
            var state = reduce(SessionState(focusedField = 4L), Event.Hold).state
            assertEquals(Phase.Choosing, state.phase)
            val recording = reduce(state, Event.ChooseMode(mode))
            state = recording.state
            assertEquals(Phase.Recording(1L, 4L), state.phase)
            assertEquals(listOf(Effect.StartMic(1L, 4L)), recording.effects)
            state = reduce(state, Event.Confirm).state
            val transcribed = reduce(state, Event.Transcribed(1L, "spoken"))
            assertEquals(Phase.Rewriting(1L, "spoken"), transcribed.state.phase)
            assertEquals(listOf(Effect.Rewrite(1L, mode, "spoken")), transcribed.effects)
            val inserted = reduce(transcribed.state, Event.Rewritten(1L, rewriteOutcome("spoken", Result.success("written")), "Office"))
            assertEquals(Phase.Inserting(1L, rewriteOutcome("spoken", Result.success("written")), "Office"), inserted.state.phase)
            assertEquals(listOf(Effect.Insert(1L, "written")), inserted.effects)
        }
    }

    @Test
    fun emptyTranscriptionIsNothingHeardAndDoesNotCopy() {
        val result = reduce(transcribing(), Event.Transcribed(1L, ""))
        assertEquals(Phase.Ready, result.state.phase)
        assertEquals(listOf(Effect.Notice(NoticeKind.NOTHING_HEARD)), result.effects)
    }

    @Test
    fun whitespaceTranscriptionIsNothingHeardAndDoesNotCopy() {
        val result = reduce(transcribing(), Event.Transcribed(1L, " \t\n"))
        assertEquals(Phase.Ready, result.state.phase)
        assertEquals(listOf(Effect.Notice(NoticeKind.NOTHING_HEARD)), result.effects)
    }

    private fun usualNext(state: SessionState): Event = when (val phase = state.phase) {
        Phase.Ready -> if (state.focusedField == null) Event.FieldFocused(1L) else Event.Tap
        Phase.Choosing -> Event.ChooseMode(RewriteMode.Stt)
        is Phase.Recording -> Event.Confirm
        is Phase.Transcribing -> Event.Transcribed(phase.sessionId, "secret")
        is Phase.Inserting -> Event.InsertSucceeded(phase.sessionId)
        is Phase.Rewriting -> Event.Rewritten(phase.sessionId, rewriteOutcome(phase.transcript, Result.success("rewritten")))
        is Phase.Inserted -> Event.PhaseTimeout(phase.sessionId)
        is Phase.AiResult -> Event.DismissResult
        is Phase.Fallback -> Event.DismissFallback
    }

    private fun transcribing(): SessionState =
        listOf(Event.FieldFocused(4L), Event.Tap, Event.Confirm)
            .fold(SessionState()) { state, event -> reduce(state, event).state }

    @Test
    fun tapDuringInsertedStartsNextSessionImmediately() {
        var state = reduce(SessionState(), Event.FieldFocused(4L)).state
        state = reduce(state, Event.Tap).state
        state = reduce(state, Event.Confirm).state
        state = reduce(state, Event.Transcribed(1L, "hello")).state
        state = reduce(state, Event.InsertSucceeded(1L)).state
        val next = reduce(state, Event.Tap)
        assertEquals(Phase.Recording(2L, 4L), next.state.phase)
        assertEquals(listOf(Effect.StartMic(2L, 4L)), next.effects)
    }

    @Test
    fun ignoresEventsForUnmatchedPhasesAndOldSessions() {
        val state = SessionState()
        assertEquals(Transition(state, emptyList()), reduce(state, Event.Confirm))
        assertTrue(reduce(state, Event.Transcribed(99L, "secret")).effects.isEmpty())
    }

    @Test
    fun focusLossCancelsAndTranscribingKeepsItsSnapshot() {
        var state = reduce(SessionState(), Event.FieldFocused(4L)).state
        state = reduce(state, Event.Tap).state
        val lost = reduce(state, Event.FieldLost)
        assertEquals(listOf(Effect.StopMic(1L, false)), lost.effects)
        state = lost.state

        state = reduce(state, Event.FieldFocused(4L)).state
        state = reduce(state, Event.Tap).state
        state = reduce(state, Event.Confirm).state
        state = reduce(state, Event.FieldFocused(8L)).state
        assertEquals(8L, state.focusedField)
        val inserted = reduce(state, Event.Transcribed(2L, "words"))
        assertEquals(listOf(Effect.Insert(2L, "words")), inserted.effects)
    }

    @Test
    fun micFailureAndServiceStopReleaseOnlyAnActiveRecording() {
        var state = reduce(SessionState(), Event.FieldFocused(2L)).state
        state = reduce(state, Event.Tap).state
        val failed = reduce(state, Event.MicFailed(1L))
        assertEquals(listOf(Effect.StopMic(1L, false), Effect.Notice(NoticeKind.MIC_UNAVAILABLE)), failed.effects)
        state = failed.state
        state = reduce(state, Event.Tap).state
        assertEquals(listOf(Effect.StopMic(2L, false)), reduce(state, Event.ServiceStopped).effects)
        assertEquals(SessionState(phase = Phase.Ready, nextSessionId = 3L), reduce(state, Event.ServiceStopped).state)
    }

    @Test
    fun transcriptBearingValuesDoNotPrintTranscript() {
        val secret = "private words"
        assertTrue(Event.Transcribed(1L, secret).toString().contains("transcriptLength=${secret.length}"))
        assertTrue(!Event.Transcribed(1L, secret).toString().contains(secret))
        assertTrue(!Effect.Insert(1L, secret).toString().contains(secret))
        assertTrue(!Effect.CopyToClipboard(secret).toString().contains(secret))
        assertTrue(!Phase.Fallback(1L, secret, InsertProblem.FIELD_CHANGED).toString().contains(secret))
    }

    @Test
    fun ignoresEveryEventNotListedForItsPhase() {
        val ready = SessionState(focusedField = 7L)
        val recording = reduce(ready, Event.Tap).state
        val transcribing = reduce(recording, Event.Confirm).state
        val inserting = reduce(transcribing, Event.Transcribed(1L, "words")).state
        val inserted = reduce(inserting, Event.InsertSucceeded(1L)).state
        val fallback = reduce(inserting, Event.InsertFailed(1L, "words", InsertProblem.FIELD_CHANGED)).state
        val allEvents = listOf(
            Event.FieldFocused(7L), Event.FieldLost, Event.Tap, Event.Confirm, Event.Cancel,
            Event.Hold, Event.ChooseMode(RewriteMode.Generate), Event.Regenerate, Event.Undo, Event.CycleProfile, Event.DismissResult,
            Event.CapReached(1L), Event.MicFailed(1L), Event.Transcribed(1L, "words"),
            Event.Rewritten(1L, rewriteOutcome("words", Result.success("rewritten"))),
            Event.NothingHeard(1L), Event.TranscriptionFailed(1L), Event.InsertSucceeded(1L),
            Event.InsertFailed(1L, "words", InsertProblem.FIELD_CHANGED), Event.DismissFallback,
            Event.PhaseTimeout(1L), Event.ScreenOff, Event.ServiceStopped,
        )
        val allowed = mapOf(
            Phase.Ready to setOf(Event.FieldFocused(7L), Event.FieldLost, Event.Tap, Event.Hold, Event.ServiceStopped),
            Phase.Choosing to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Tap, Event.ChooseMode(RewriteMode.Generate), Event.ServiceStopped),
            recording.phase to setOf(Event.Confirm, Event.Cancel, Event.CapReached(1L), Event.MicFailed(1L), Event.FieldLost, Event.FieldFocused(8L), Event.ScreenOff, Event.ServiceStopped),
            transcribing.phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Transcribed(1L, "words"), Event.NothingHeard(1L), Event.TranscriptionFailed(1L), Event.ServiceStopped),
            inserting.phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.InsertSucceeded(1L), Event.InsertFailed(1L, "words", InsertProblem.FIELD_CHANGED), Event.ServiceStopped),
            inserted.phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Tap, Event.Hold, Event.PhaseTimeout(1L), Event.ServiceStopped),
            (inserting.copy(phase = Phase.Rewriting(1L, "words"))).phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Rewritten(1L, rewriteOutcome("words", Result.success("rewritten"))), Event.ServiceStopped),
            (inserted.copy(phase = Phase.AiResult(1L, rewriteOutcome("words", Result.success("rewritten")), RewriteMode.Generate, "Office"))).phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Regenerate, Event.CycleProfile, Event.Undo, Event.DismissResult, Event.PhaseTimeout(1L), Event.ServiceStopped),
            fallback.phase to setOf(Event.FieldFocused(8L), Event.FieldLost, Event.Tap, Event.DismissFallback, Event.PhaseTimeout(1L), Event.ServiceStopped),
        )
        val choosing = ready.copy(phase = Phase.Choosing)
        val rewriting = inserting.copy(phase = Phase.Rewriting(1L, "words"))
        val aiResult = inserted.copy(phase = Phase.AiResult(1L, rewriteOutcome("words", Result.success("rewritten")), RewriteMode.Generate, "Office"))
        listOf(ready, choosing, recording, transcribing, inserting, rewriting, inserted, aiResult, fallback).forEach { state ->
            val listed = allowed.getValue(state.phase)
            allEvents.filterNot { it in listed }.forEach { event ->
                assertEquals("${state.phase} + $event", Transition(state, emptyList()), reduce(state, event))
            }
        }
    }

    @Test
    fun closeMenuLeavesChoosingForReady() {
        val choosing = SessionState(focusedField = 4L, phase = Phase.Choosing)
        assertEquals(Transition(choosing.copy(phase = Phase.Ready), emptyList()), reduce(choosing, Event.CloseMenu))
    }

    @Test
    fun closeMenuIsIgnoredOutsideChoosing() {
        listOf(
            SessionState(focusedField = 4L),
            SessionState(focusedField = 4L, phase = Phase.Recording(1L, 4L)),
            SessionState(focusedField = 4L, phase = Phase.Transcribing(1L, 4L)),
            SessionState(focusedField = 4L, phase = Phase.Inserting(1L)),
            SessionState(focusedField = 4L, phase = Phase.Rewriting(1L, "words")),
            SessionState(focusedField = 4L, phase = Phase.Inserted(1L)),
            SessionState(focusedField = 4L, phase = Phase.Fallback(1L, "words", InsertProblem.FIELD_CHANGED)),
        ).forEach { state ->
            assertEquals("${state.phase}", Transition(state, emptyList()), reduce(state, Event.CloseMenu))
        }
    }

    @Test
    fun randomEventsNeverLeakTheMicOrInsertTwice() {
        val random = Random(4217)
        // Mostly the current session, sometimes a stale one.
        fun events(session: Long) = listOf(
            Event.FieldFocused(1L), Event.FieldFocused(2L), Event.FieldLost, Event.Tap, Event.Tap, Event.Confirm,
            Event.Cancel, Event.CapReached(session), Event.MicFailed(session), Event.Transcribed(session, "secret"),
            Event.NothingHeard(session), Event.TranscriptionFailed(session), Event.InsertSucceeded(session),
            Event.InsertFailed(session, "secret", InsertProblem.FIELD_CHANGED), Event.DismissFallback,
            Event.PhaseTimeout(session), Event.ScreenOff, Event.ServiceStopped,
        )
        var state = SessionState()
        var recording: Long? = null
        val inserted = mutableSetOf<Long>()
        repeat(10_000) {
            val session = state.nextSessionId - if (random.nextInt(5) == 0) 2L else 1L
            // Half of the time take the normal next step, otherwise deep states are rarely reached.
            val event = if (random.nextBoolean()) usualNext(state) else events(session).random(random)
            val result = reduce(state, event)
            for (effect in result.effects) when (effect) {
                is Effect.StartMic -> { assertEquals(null, recording); assertTrue(event == Event.Tap || event is Event.ChooseMode); recording = effect.sessionId }
                is Effect.StopMic -> { assertEquals(recording, effect.sessionId); recording = null }
                is Effect.Insert -> assertTrue("inserted twice", inserted.add(effect.sessionId))
                is Effect.CopyToClipboard -> assertTrue(event is Event.InsertFailed)
                is Effect.Transcribe, is Effect.Rewrite, is Effect.ScheduleTimeout, is Effect.Notice -> Unit
            }
            assertEquals(result.state.phase is Phase.Recording, recording != null)
            state = result.state
        }
        assertTrue("the walk should reach insertion often", inserted.size > 50)
    }
}
