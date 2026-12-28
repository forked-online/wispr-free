package online.forked.wisprfree.dictation.session

/**
 * Drives one dictation. Pure: the service feeds events in and carries the effects out.
 *
 * ```
 * Ready        Tap (with a focused field)                  → Recording     StartMic
 *              Hold                                        → Choosing
 * Choosing     ChooseMode, Tap                             → Recording     StartMic
 *              CloseMenu, FieldLost                        → Ready
 * Recording    Confirm, CapReached                         → Transcribing  StopMic(keep), Transcribe
 *              Cancel, focus lost or moved, ScreenOff      → Ready         StopMic(discard)
 *              MicFailed                                   → Ready         StopMic(discard), Notice
 * Transcribing Transcribed                                 → Inserting     Insert
 *              NothingHeard, blank Transcribed             → Ready         Notice
 *              TranscriptionFailed                         → Ready         Notice
 * Inserting    InsertSucceeded                             → Inserted      ScheduleTimeout(0.9 s)
 *              InsertFailed                                → Fallback      CopyToClipboard, ScheduleTimeout(60 s)
 * Inserted     PhaseTimeout                                → Ready
 *              Tap (with a focused field)                  → Recording     StartMic
 * Fallback     DismissFallback, Tap, PhaseTimeout          → Ready
 * any          ServiceStopped                              → Ready, no field (StopMic if recording)
 * ```
 *
 * Focus changes only update `focusedField`, except while recording. Whether the text may still
 * go into the original field is decided in Rust (`decide`). Results of old sessions are ignored.
 */
data class SessionState(
    val focusedField: Long? = null,
    val phase: Phase = Phase.Ready,
    val nextSessionId: Long = 1L,
    val mode: RewriteMode = RewriteMode.Stt,
)

sealed interface Phase {
    data object Ready : Phase
    data object Choosing : Phase
    data class Recording(val sessionId: Long, val fieldId: Long) : Phase
    data class Transcribing(val sessionId: Long, val fieldId: Long) : Phase
    data class Inserting(val sessionId: Long, val ai: RewriteOutcome? = null, val profile: String = "") : Phase
    data class Inserted(val sessionId: Long) : Phase
    data class Rewriting(val sessionId: Long, val transcript: String) : Phase {
        override fun toString() = "Rewriting(sessionId=$sessionId, transcriptLength=${transcript.length})"
    }
    data class AiResult(val sessionId: Long, val outcome: RewriteOutcome, val mode: RewriteMode, val profile: String) : Phase {
        override fun toString() = "AiResult(sessionId=$sessionId, textLength=${outcome.text.length}, failure=${outcome.failure})"
    }
    data class Fallback(val sessionId: Long, val transcript: String, val reason: InsertProblem) : Phase {
        override fun toString(): String = "Fallback(sessionId=$sessionId, transcriptLength=${transcript.length}, reason=$reason)"
    }
}

sealed interface Event {
    data class FieldFocused(val fieldId: Long) : Event
    data object FieldLost : Event
    data object Tap : Event
    data object Hold : Event
    data class ChooseMode(val mode: RewriteMode) : Event
    data object CloseMenu : Event
    data object Confirm : Event
    data object Cancel : Event
    data class CapReached(val sessionId: Long) : Event
    data class MicFailed(val sessionId: Long) : Event
    data class Transcribed(val sessionId: Long, val transcript: String) : Event {
        override fun toString(): String = "Transcribed(sessionId=$sessionId, transcriptLength=${transcript.length})"
    }
    data class Rewritten(val sessionId: Long, val outcome: RewriteOutcome, val profile: String = "") : Event {
        override fun toString() = "Rewritten(sessionId=$sessionId, textLength=${outcome.text.length}, failure=${outcome.failure})"
    }
    data object Regenerate : Event
    data object Undo : Event
    data object CycleProfile : Event
    data object DismissResult : Event
    data class NothingHeard(val sessionId: Long) : Event
    data class TranscriptionFailed(val sessionId: Long, val notice: NoticeKind = NoticeKind.TRANSCRIPTION_FAILED) : Event
    data class InsertSucceeded(val sessionId: Long) : Event
    data class InsertFailed(val sessionId: Long, val transcript: String, val reason: InsertProblem) : Event {
        override fun toString(): String = "InsertFailed(sessionId=$sessionId, transcriptLength=${transcript.length}, reason=$reason)"
    }
    data object DismissFallback : Event
    data class PhaseTimeout(val sessionId: Long) : Event
    data object ScreenOff : Event
    data object ServiceStopped : Event
}

sealed interface Effect {
    data class StartMic(val sessionId: Long, val fieldId: Long) : Effect
    data class StopMic(val sessionId: Long, val keepAudio: Boolean) : Effect
    data class Transcribe(val sessionId: Long) : Effect
    data class Insert(val sessionId: Long, val transcript: String) : Effect {
        override fun toString(): String = "Insert(sessionId=$sessionId, transcriptLength=${transcript.length})"
    }
    data class Rewrite(val sessionId: Long, val mode: RewriteMode, val transcript: String) : Effect {
        override fun toString() = "Rewrite(sessionId=$sessionId, mode=$mode, transcriptLength=${transcript.length})"
    }
    data class CopyToClipboard(val transcript: String) : Effect {
        override fun toString(): String = "CopyToClipboard(transcriptLength=${transcript.length})"
    }
    data class ScheduleTimeout(val sessionId: Long, val millis: Long) : Effect
    data class Notice(val kind: NoticeKind) : Effect
}

/** Why the text could not be put in the field; the transcript is on the clipboard instead. */
enum class InsertProblem { FIELD_CHANGED, FIELD_GONE, FIELD_UNUSABLE, UNCONFIRMED }

enum class NoticeKind { MIC_UNAVAILABLE, NOTHING_HEARD, TRANSCRIPTION_FAILED, NEEDS_MICROPHONE, NEEDS_MODEL, MODEL_SWITCH_FAILED, VOICE_CHANGE_FAILED, COPY_FAILED }

data class Transition(val state: SessionState, val effects: List<Effect>)

private const val INSERTED_MILLIS = 900L
private const val FALLBACK_MILLIS = 60_000L

fun reduce(state: SessionState, event: Event): Transition {
    fun ignored() = Transition(state, emptyList())
    fun go(phase: Phase, vararg effects: Effect) = Transition(state.copy(phase = phase), effects.toList())
    fun focus(fieldId: Long?) = Transition(state.copy(focusedField = fieldId), emptyList())

    fun startRecording(): Transition {
        val fieldId = state.focusedField ?: return ignored()
        val sessionId = state.nextSessionId
        return Transition(
            state.copy(phase = Phase.Recording(sessionId, fieldId), nextSessionId = sessionId + 1),
            listOf(Effect.StartMic(sessionId, fieldId)),
        )
    }

    fun finishRecording(phase: Phase.Recording) = go(
        Phase.Transcribing(phase.sessionId, phase.fieldId),
        Effect.StopMic(phase.sessionId, keepAudio = true),
        Effect.Transcribe(phase.sessionId),
    )

    fun discardRecording(phase: Phase.Recording, focusedField: Long?, vararg more: Effect) = Transition(
        state.copy(focusedField = focusedField, phase = Phase.Ready),
        listOf(Effect.StopMic(phase.sessionId, keepAudio = false)) + more,
    )

    if (event == Event.ServiceStopped) {
        val effects = (state.phase as? Phase.Recording)?.let { listOf(Effect.StopMic(it.sessionId, false)) }.orEmpty()
        return Transition(state.copy(focusedField = null, phase = Phase.Ready), effects)
    }

    return when (val phase = state.phase) {
        Phase.Ready -> when (event) {
            is Event.FieldFocused -> focus(event.fieldId)
            Event.FieldLost -> focus(null)
            Event.Tap -> startRecording().let { it.copy(state = it.state.copy(mode = RewriteMode.Stt)) }
            Event.Hold -> go(Phase.Choosing)
            else -> ignored()
        }

        Phase.Choosing -> when (event) {
            is Event.FieldFocused -> focus(event.fieldId)
            Event.FieldLost -> go(Phase.Ready)
            Event.Tap -> startRecording().let { it.copy(state = it.state.copy(mode = RewriteMode.Stt)) }
            is Event.ChooseMode -> startRecording().let { it.copy(state = it.state.copy(mode = event.mode)) }
            Event.CloseMenu -> go(Phase.Ready)
            else -> ignored()
        }

        is Phase.Recording -> when (event) {
            Event.Confirm -> finishRecording(phase)
            is Event.CapReached -> if (event.sessionId == phase.sessionId) finishRecording(phase) else ignored()
            Event.Cancel, Event.ScreenOff -> discardRecording(phase, state.focusedField)
            Event.FieldLost -> discardRecording(phase, null)
            is Event.FieldFocused ->
                if (event.fieldId == phase.fieldId) ignored() else discardRecording(phase, event.fieldId)
            is Event.MicFailed ->
                if (event.sessionId == phase.sessionId) {
                    discardRecording(phase, state.focusedField, Effect.Notice(NoticeKind.MIC_UNAVAILABLE))
                } else {
                    ignored()
                }
            else -> ignored()
        }

        is Phase.Transcribing -> when {
            event is Event.FieldFocused -> focus(event.fieldId)
            event == Event.FieldLost -> focus(null)
            // Never insert or copy a blank text: it would wipe the selection or the clipboard.
            event is Event.Transcribed && event.sessionId == phase.sessionId && event.transcript.isBlank() ->
                go(Phase.Ready, Effect.Notice(NoticeKind.NOTHING_HEARD))
            event is Event.Transcribed && event.sessionId == phase.sessionId ->
                if (state.mode == RewriteMode.Stt) {
                    go(Phase.Inserting(phase.sessionId), Effect.Insert(phase.sessionId, event.transcript))
                } else {
                    go(Phase.Rewriting(phase.sessionId, event.transcript), Effect.Rewrite(phase.sessionId, state.mode, event.transcript))
                }
            event is Event.NothingHeard && event.sessionId == phase.sessionId ->
                go(Phase.Ready, Effect.Notice(NoticeKind.NOTHING_HEARD))
            event is Event.TranscriptionFailed && event.sessionId == phase.sessionId ->
                go(Phase.Ready, Effect.Notice(event.notice))
            else -> ignored()
        }

        is Phase.Inserting -> when {
            event is Event.FieldFocused -> focus(event.fieldId)
            event == Event.FieldLost -> focus(null)
            event is Event.InsertSucceeded && event.sessionId == phase.sessionId ->
                if (phase.ai == null) go(Phase.Inserted(phase.sessionId), Effect.ScheduleTimeout(phase.sessionId, INSERTED_MILLIS))
                else go(Phase.AiResult(phase.sessionId, phase.ai, state.mode, phase.profile))
            event is Event.InsertFailed && event.sessionId == phase.sessionId ->
                go(
                    Phase.Fallback(phase.sessionId, event.transcript, event.reason),
                    Effect.CopyToClipboard(event.transcript),
                    Effect.ScheduleTimeout(phase.sessionId, FALLBACK_MILLIS),
                )
            else -> ignored()
        }

        is Phase.Rewriting -> when {
            event is Event.FieldFocused -> focus(event.fieldId)
            event == Event.FieldLost -> focus(null)
            event is Event.Rewritten && event.sessionId == phase.sessionId ->
                go(Phase.Inserting(phase.sessionId, event.outcome, event.profile), Effect.Insert(phase.sessionId, event.outcome.text))
            else -> ignored()
        }

        is Phase.Inserted -> when {
            event is Event.FieldFocused -> focus(event.fieldId)
            event == Event.FieldLost -> focus(null)
            event == Event.Tap -> startRecording()
            event == Event.Hold -> go(Phase.Choosing)
            event is Event.PhaseTimeout && event.sessionId == phase.sessionId -> go(Phase.Ready)
            else -> ignored()
        }

        is Phase.AiResult -> when (event) {
            is Event.FieldFocused -> focus(event.fieldId)
            Event.FieldLost -> focus(null)
            is Event.PhaseTimeout -> if (event.sessionId == phase.sessionId) go(Phase.Ready) else ignored()
            Event.Regenerate, Event.CycleProfile -> go(
                Phase.Rewriting(phase.sessionId, phase.outcome.text),
                Effect.Rewrite(phase.sessionId, phase.mode, phase.outcome.text),
            )
            Event.Undo, Event.DismissResult -> go(Phase.Ready)
            else -> ignored()
        }

        is Phase.Fallback -> when {
            event is Event.FieldFocused -> focus(event.fieldId)
            event == Event.FieldLost -> focus(null)
            event == Event.Tap || event == Event.DismissFallback -> go(Phase.Ready)
            event is Event.PhaseTimeout && event.sessionId == phase.sessionId -> go(Phase.Ready)
            else -> ignored()
        }
    }
}
