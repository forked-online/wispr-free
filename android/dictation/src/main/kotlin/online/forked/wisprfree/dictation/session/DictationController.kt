package online.forked.wisprfree.dictation.session

import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.dictation.capture.PcmSource
import online.forked.wisprfree.dictation.capture.Recording
import online.forked.wisprfree.dictation.engine.EngineHolder
import online.forked.wisprfree.dictation.engine.TranscriptionResult
import online.forked.wisprfree.dictation.insertion.FieldAccess
import online.forked.wisprfree.dictation.insertion.InsertResult
import online.forked.wisprfree.dictation.insertion.Inserter
import java.util.concurrent.Executors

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

    /** A short note that [choice] is now the active profile. */
    fun profileChosen(choice: AiProfileChoice)

    /** Makes the downloaded model [id] active; its display name, or null when that failed. Blocks. */
    fun activateModel(id: String): String?

    /** A short note that the model named [name] loads on the next dictation. */
    fun modelChosen(name: String)

    /** Makes the downloaded voice [id] the one that reads aloud; its display name, or null when that failed. Blocks. */
    fun activateVoice(id: String): String?
    fun voiceChosen(name: String)

    /** Saves the next reading speed and returns it, or null when that failed. Blocks. */
    fun nextReadingSpeed(): Float?
    fun readingSpeedChosen(speed: Float)

    /** Opens the app on its voices. */
    fun openVoices()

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
class DictationController(
    private val platform: Platform,
    private val engine: EngineHolder,
    private val ai: AiRewriter? = null,
) {
    /** What one dictation holds on to. The snapshot contains the user's text, so drop it early. */
    private class Session(val field: FieldAccess, val atStart: FieldSnapshot, val mode: RewriteMode, val fieldId: Long) {
        var recording: Recording? = null
        var rewriteInput: RewriteInput? = null
        var writtenText: String? = null
        var activeProfile = ""
    }

    @Volatile var state = SessionState()
        private set
    private var session: Session? = null
    private val events = ArrayDeque<Event>()
    private var dispatching = false
    private var stopped = false
    private var savingModel = false
    private val inserter = Inserter(platform::schedule, platform::log)
    private val aiWorker = Executors.newSingleThreadExecutor { task -> Thread(task, "wispr-rewrite") }

    private val listener = object : Recording.Listener {
        override fun onLevel(sessionId: Long, level: Float) = platform.post { platform.showLevel(level) }
        override fun onCapReached(sessionId: Long) = platform.post { dispatch(Event.CapReached(sessionId)) }
        override fun onFailed(sessionId: Long) = platform.post { dispatch(Event.MicFailed(sessionId)) }
    }

    fun onTap() {
        start(RewriteMode.Stt)
    }

    /** Opens the hold menu (with AI writing off: speech to text and the model). True when it opened. */
    fun onHold(): Boolean {
        if (stopped || savingModel || (state.phase != Phase.Ready && state.phase !is Phase.Inserted)) return false
        dispatch(Event.Hold)
        return state.phase == Phase.Choosing
    }

    fun closeMenu() {
        if (!stopped && state.phase == Phase.Choosing) dispatch(Event.CloseMenu)
    }

    /** Closes the menu at once; the profile is saved off the main thread, then the bubble is redrawn. */
    fun chooseProfile(id: String) {
        if (stopped || state.phase != Phase.Choosing || ai == null) return
        dispatch(Event.CloseMenu)
        aiWorker.execute {
            val choice = ai.setActive(id)
            platform.post {
                if (choice == null) return@post platform.log("AI profile select failed")
                platform.profileChosen(choice)
                platform.render(state)
            }
        }
    }

    /**
     * Closes the menu at once and saves the choice off the main thread. The menu only opens from
     * Ready or Inserted, so nothing is recording; the engine loads the new model on the next dictation.
     */
    fun chooseModel(id: String) {
        if (stopped || savingModel || state.phase != Phase.Choosing) return
        savingModel = true
        dispatch(Event.CloseMenu)
        aiWorker.execute {
            val name = platform.activateModel(id)
            platform.post {
                savingModel = false
                if (stopped) return@post
                if (name == null) platform.notice(NoticeKind.MODEL_SWITCH_FAILED) else platform.modelChosen(name)
            }
        }
    }

    /** "More…" in a picker: the full list lives in the app. */
    fun openPickerApp() {
        if (stopped || state.phase != Phase.Choosing) return
        dispatch(Event.CloseMenu)
        platform.openApp()
    }

    fun chooseVoice(id: String) = changeReading({ platform.activateVoice(id) }, platform::voiceChosen)

    fun cycleReadingSpeed() = changeReading(platform::nextReadingSpeed, platform::readingSpeedChosen)

    /** Closes the menu at once and saves off the main thread. Dictation uses none of it, so it may go on. */
    private fun <T : Any> changeReading(save: () -> T?, saved: (T) -> Unit) {
        if (stopped || state.phase != Phase.Choosing) return
        dispatch(Event.CloseMenu)
        aiWorker.execute {
            val new = save()
            platform.post {
                if (stopped) return@post
                if (new == null) platform.notice(NoticeKind.VOICE_CHANGE_FAILED) else saved(new)
            }
        }
    }

    /** "Preview voices…": the app has the speakers and their samples. */
    fun openVoices() {
        if (stopped || state.phase != Phase.Choosing) return
        dispatch(Event.CloseMenu)
        platform.openVoices()
    }

    fun chooseMode(mode: RewriteMode) {
        if (mode == RewriteMode.Stt) {
            onTap()
            return
        }
        start(mode, Event.ChooseMode(mode))
    }

    private fun start(mode: RewriteMode, event: Event = Event.Tap) {
        if (stopped || savingModel || (state.phase != Phase.Ready && state.phase !is Phase.Inserted && state.phase != Phase.Choosing)) return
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
        val fieldId = state.focusedField ?: return dispatch(Event.FieldLost)
        session = Session(field, atStart, mode, fieldId)
        dispatch(event)
    }

    fun regenerate() {
        val target = session ?: return
        val phase = state.phase as? Phase.AiResult ?: return
        val current = try {
            target.field.snapshot()
        } catch (error: Exception) {
            platform.log("regenerate snapshot error=${error.javaClass.simpleName}")
            null
        }
        if (undoText(target.atStart.text, target.writtenText ?: phase.outcome.text, current?.text) == null) return
        if (!target.field.setText(target.atStart.text, target.atStart.selEnd.coerceAtLeast(0))) return
        target.writtenText = null
        dispatch(Event.Regenerate)
    }

    fun undo() {
        val target = session ?: return
        val phase = state.phase as? Phase.AiResult ?: return
        val current = try {
            target.field.snapshot()
        } catch (error: Exception) {
            platform.log("undo snapshot error=${error.javaClass.simpleName}")
            null
        }
        val original = undoText(target.atStart.text, target.writtenText ?: phase.outcome.text, current?.text) ?: return
        if (target.field.setText(original, target.atStart.selEnd.coerceAtLeast(0))) dispatch(Event.Undo)
    }

    fun cycleProfile() {
        val target = session ?: return
        if (state.phase !is Phase.AiResult || ai == null) return
        aiWorker.execute {
            try {
                target.activeProfile = ai.cycleProfile()
                platform.post { regenerate() }
            } catch (error: Exception) {
                platform.post { platform.log("AI profile switch failed=${error.javaClass.simpleName}") }
            }
        }
    }

    fun dismissResult() {
        if (state.phase is Phase.AiResult) dispatch(Event.DismissResult)
    }

    /** Frees the model unless a dictation needs it. */
    fun trimMemory() {
        if (state.phase !is Phase.Recording && state.phase !is Phase.Transcribing) engine.trimMemory()
    }

    fun shutdown() {
        dispatch(Event.ServiceStopped)
        stopped = true
        engine.shutdown()
        aiWorker.shutdownNow()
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
            is Effect.Rewrite -> rewrite(effect)
            is Effect.CopyToClipboard -> if (!platform.copy(effect.transcript)) platform.notice(NoticeKind.COPY_FAILED)
            is Effect.ScheduleTimeout -> platform.schedule(effect.millis) { dispatch(Event.PhaseTimeout(effect.sessionId)) }
            is Effect.Notice -> platform.notice(effect.kind)
        }
    }

    private fun rewrite(effect: Effect.Rewrite) {
        val target = session ?: return
        val client = ai
        val currentText = if (effect.mode == RewriteMode.Generate) {
            try {
                target.field.snapshot()?.text ?: target.atStart.text
            } catch (error: Exception) {
                platform.log("rewrite context snapshot error=${error.javaClass.simpleName}")
                target.atStart.text
            }
        } else {
            ""
        }
        val input = target.rewriteInput ?: rewriteInput(effect.mode, effect.transcript, currentText).also {
            target.rewriteInput = it
        }
        aiWorker.execute {
            if (target.activeProfile.isBlank()) {
                target.activeProfile = try {
                    client?.activeProfileName().orEmpty()
                } catch (error: Exception) {
                    platform.log("active profile read error=${error.javaClass.simpleName}")
                    ""
                }
            }
            val rewriter = client ?: RewriteCall { throw RewriteException(RewriteFailure.DISABLED) }
            val outcome = if (state.focusedField != target.fieldId) {
                rewriteOutcome(input.spoken, Result.failure(RewriteException(RewriteFailure.FIELD_UNAVAILABLE)))
            } else {
                executeRewrite(input, rewriter)
            }
            val profile = target.activeProfile
            platform.post { dispatch(Event.Rewritten(effect.sessionId, outcome, profile)) }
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
            if (result == InsertResult.Inserted && target.mode != RewriteMode.Stt) {
                target.writtenText = try {
                    target.field.snapshot()?.text
                } catch (error: Exception) {
                    platform.log("rewrite result snapshot error=${error.javaClass.simpleName}")
                    null
                }
            }
        }
    }

    private fun eventFor(result: TranscriptionResult, sessionId: Long): Event = when (result) {
        is TranscriptionResult.Text -> Event.Transcribed(sessionId, result.text)
        TranscriptionResult.NothingHeard -> Event.NothingHeard(sessionId)
        TranscriptionResult.NoModel -> Event.TranscriptionFailed(sessionId, NoticeKind.NEEDS_MODEL)
        is TranscriptionResult.Failed -> Event.TranscriptionFailed(sessionId)
    }
}
