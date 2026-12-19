package online.forked.wisprfree.dictation.session

import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.dictation.capture.PcmSource
import online.forked.wisprfree.dictation.capture.Recording
import online.forked.wisprfree.dictation.engine.EngineHolder
import online.forked.wisprfree.dictation.engine.TranscriptionResult
import online.forked.wisprfree.dictation.insertion.FieldAccess
import online.forked.wisprfree.dictation.insertion.InsertResult
import online.forked.wisprfree.dictation.insertion.Inserter

/** What the controller needs from Android. */
interface Platform {
    /** The text box that has focus now. */
    fun focusedField(): FieldAccess?
    fun hasMicPermission(): Boolean
    fun openMicrophone(): PcmSource
    fun openApp()
    fun copy(text: String): Boolean
    fun notice(kind: NoticeKind)
    fun render(state: SessionState)
    fun showLevel(level: Float)

    /** Runs the task on the main thread; callable from any thread. */
    fun post(task: () -> Unit)
    fun schedule(delayMillis: Long, task: () -> Unit)
    fun log(line: String)
}

/** How long the recording thread may need to finish its last read and release the microphone. */
private const val STOP_MILLIS = 2_000L

/**
 * Feeds events to [reduce] and carries out its effects. Lives on the main thread: callbacks from
 * the recording and engine threads are posted there, so nothing here needs a lock.
 */
class DictationController(private val platform: Platform, private val engine: EngineHolder) {
    /** What one dictation holds on to. The snapshot contains the user's text, so drop it early. */
    private class Session(val field: FieldAccess, val atStart: FieldSnapshot) {
        var recording: Recording? = null
    }

    var state = SessionState()
        private set
    private var session: Session? = null
    private val events = ArrayDeque<Event>()
    private var dispatching = false
    private var stopped = false
    private val inserter = Inserter(platform::schedule, platform::log)

    private val listener = object : Recording.Listener {
        override fun onLevel(sessionId: Long, level: Float) = platform.post { platform.showLevel(level) }
        override fun onCapReached(sessionId: Long) = platform.post { dispatch(Event.CapReached(sessionId)) }
        override fun onFailed(sessionId: Long) = platform.post { dispatch(Event.MicFailed(sessionId)) }
    }

    fun onTap() {
        if (stopped || (state.phase != Phase.Ready && state.phase !is Phase.Inserted)) return
        val missing = when {
            !platform.hasMicPermission() -> NoticeKind.NEEDS_MICROPHONE
            !engine.hasActiveModel() -> NoticeKind.NEEDS_MODEL
            else -> null
        }
        if (missing != null) {
            platform.notice(missing)
            platform.openApp()
            return
        }
        val field = platform.focusedField()
        val atStart = field?.snapshot() ?: return dispatch(Event.FieldLost)
        session = Session(field, atStart)
        dispatch(Event.Tap)
    }

    /** Frees the model unless a dictation needs it. */
    fun trimMemory() {
        if (session == null) engine.trimMemory()
    }

    fun shutdown() {
        dispatch(Event.ServiceStopped)
        stopped = true
        engine.shutdown()
    }

    /** An effect may dispatch the next event itself; the queue keeps them one after another. */
    fun dispatch(event: Event) {
        if (stopped) return
        events += event
        if (dispatching) return
        dispatching = true
        try {
            while (events.isNotEmpty()) {
                val (next, effects) = reduce(state, events.removeFirst())
                val changed = next != state
                state = next
                if (changed) platform.render(next)
                effects.forEach(::perform)
                if (next.phase is Phase.Ready || next.phase is Phase.Inserted || next.phase is Phase.Fallback) {
                    session = null
                }
            }
        } finally {
            dispatching = false
        }
    }

    private fun perform(effect: Effect) {
        when (effect) {
            is Effect.StartMic -> {
                session?.recording = Recording(effect.sessionId, platform::openMicrophone, listener, platform::log)
                    .also { it.start() }
                engine.warmUp()
            }
            is Effect.StopMic -> {
                session?.recording?.stop(effect.keepAudio)
                if (!effect.keepAudio) engine.releaseAfterUse()
            }
            is Effect.Transcribe -> {
                val recording = session?.recording
                engine.transcribe({ recording?.awaitAudio(STOP_MILLIS) }) { result ->
                    dispatch(eventFor(result, effect.sessionId))
                }
            }
            is Effect.Insert -> insert(effect)
            is Effect.CopyToClipboard -> if (!platform.copy(effect.transcript)) platform.notice(NoticeKind.COPY_FAILED)
            is Effect.ScheduleTimeout -> platform.schedule(effect.millis) { dispatch(Event.PhaseTimeout(effect.sessionId)) }
            is Effect.Notice -> platform.notice(effect.kind)
        }
    }

    private fun insert(effect: Effect.Insert) {
        val target = checkNotNull(session) { "an insertion always has a session" }
        inserter.insert(target.atStart, target.field, effect.transcript) { result ->
            dispatch(
                when (result) {
                    InsertResult.Inserted -> Event.InsertSucceeded(effect.sessionId)
                    is InsertResult.Failed -> Event.InsertFailed(effect.sessionId, effect.transcript, result.reason)
                },
            )
        }
    }

    private fun eventFor(result: TranscriptionResult, sessionId: Long): Event = when (result) {
        is TranscriptionResult.Text -> Event.Transcribed(sessionId, result.text)
        TranscriptionResult.NothingHeard -> Event.NothingHeard(sessionId)
        TranscriptionResult.NoModel -> Event.TranscriptionFailed(sessionId, NoticeKind.NEEDS_MODEL)
        is TranscriptionResult.Failed -> Event.TranscriptionFailed(sessionId)
    }
}
