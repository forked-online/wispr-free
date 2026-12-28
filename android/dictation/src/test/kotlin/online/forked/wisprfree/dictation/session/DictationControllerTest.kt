package online.forked.wisprfree.dictation.session

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.FieldSnapshot
import online.forked.wisprfree.dictation.capture.FakeSource
import online.forked.wisprfree.dictation.engine.EngineHolder
import online.forked.wisprfree.dictation.engine.SpeechEngine
import online.forked.wisprfree.dictation.insertion.FieldAccess
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Whole dictations with the real recorder, engine holder, state machine, inserter and Rust code.
 * Only the microphone, the model, the text box and Android are fake.
 */
class DictationControllerTest {
    /** Stands in for the main thread's message queue. */
    private val main = LinkedBlockingQueue<() -> Unit>()
    private val timeouts = ArrayDeque<Pair<Long, () -> Unit>>()
    private val notices = mutableListOf<NoticeKind>()
    private val phases = mutableListOf<String>()
    private val copied = mutableListOf<String>()
    private val chosen = CopyOnWriteArrayList<AiProfileChoice>()
    private val activated = CopyOnWriteArrayList<String>()
    private val modelsChosen = CopyOnWriteArrayList<String>()
    private val log = CopyOnWriteArrayList<String>()
    private val closed = CountDownLatch(1)
    private var appOpened = 0
    private val voiceCalls = CopyOnWriteArrayList<String>()
    @Volatile private var voiceSaves = true
    private var permission = true
    private var copyWorks = true
    private var source = FakeSource(listOf(ShortArray(800) { 1000 }))
    private val box = TextBox()
    private val fakeAi = FakeAi()
    @Volatile private var model: String? = "m1"
    @Volatile private var speech: () -> String = { "Hello there." }

    private val engine = EngineHolder({ model }, { FakeEngine() }, { main += { it.run() } }, { log += it })
    private val controller = DictationController(FakePlatform(), engine, fakeAi)

    @After fun tearDown() {
        source.unblock.countDown()
        controller.shutdown()
    }

    @Test fun closeMenuAfterHoldRendersThePlainBubble() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        assertEquals(Phase.Choosing, controller.state.phase)
        controller.closeMenu()
        assertEquals(Phase.Ready, controller.state.phase)
        assertEquals(listOf("Ready", "Choosing", "Ready"), phases)
        assertTrue(source.calls.isEmpty())
    }

    @Test fun chooseProfileSetsItActiveAndReturnsToReadyWithoutRecording() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.chooseProfile("friendly")
        assertEquals(Phase.Ready, controller.state.phase)
        runUntil { chosen.isNotEmpty() }
        assertEquals("friendly", fakeAi.active)
        assertEquals(listOf(AiProfileChoice("friendly", "Friendly", "#53e0a4")), chosen.toList())
        assertEquals("Ready", phases.last())
        assertTrue(source.calls.isEmpty())
    }

    @Test fun moreProfilesClosesTheMenuAndOpensTheApp() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.openPickerApp()
        assertEquals(Phase.Ready, controller.state.phase)
        assertEquals(1, appOpened)
    }

    @Test fun holdOpensTheMenuWhileAiWritingIsOff() {
        fakeAi.enabled = false
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        assertEquals(Phase.Choosing, controller.state.phase)
        assertEquals(listOf("Ready", "Choosing"), phases)
    }

    @Test fun onHoldReportsWhetherTheMenuOpened() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onTap()
        assertTrue(controller.state.phase is Phase.Recording)
        assertFalse(controller.onHold())
        assertTrue(controller.state.phase is Phase.Recording)
    }

    @Test fun onHoldReturnsTrueWhenTheMenuOpens() {
        controller.dispatch(Event.FieldFocused(1))
        assertTrue(controller.onHold())
        assertEquals(Phase.Choosing, controller.state.phase)
    }

    @Test fun chooseModelActivatesItAndReturnsToReadyWithoutRecording() {
        fakeAi.enabled = false
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.chooseModel("m2")
        assertEquals(Phase.Ready, controller.state.phase)
        runUntil { modelsChosen.isNotEmpty() }
        assertEquals(listOf("m2"), activated.toList())
        assertEquals(listOf("Model two"), modelsChosen.toList())
        assertEquals("Ready", phases.last())
        assertTrue(source.calls.isEmpty())
    }

    @Test fun aTapCannotStartDictationUntilTheModelChoiceIsSaved() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.chooseModel("m2")
        // The worker completion has not been delivered on the main thread yet.
        controller.onTap()
        assertEquals(Phase.Ready, controller.state.phase)
        assertTrue(source.calls.isEmpty())

        runUntil { modelsChosen.isNotEmpty() }
        controller.onTap()
        assertTrue(controller.state.phase is Phase.Recording)
    }

    @Test fun chooseModelOutsideTheMenuDoesNothing() {
        controller.dispatch(Event.FieldFocused(1))
        controller.chooseModel("m2")
        startRecording()
        controller.chooseModel("m2")
        assertTrue(activated.isEmpty())
    }

    @Test fun chooseVoiceClosesTheMenuAndNeverRecords() {
        openMenu()
        controller.chooseVoice("kokoro")
        assertEquals("closed at once", Phase.Ready, controller.state.phase)
        runUntil { voiceCalls.size == 2 }
        assertEquals(listOf("activate kokoro on wispr-rewrite", "chose Voice two"), voiceCalls)
        assertNothingRecorded()
        assertTrue("the speech model stays", activated.isEmpty())
    }

    @Test fun cyclingTheReadingSpeedClosesTheMenuAndNeverRecords() {
        openMenu()
        controller.cycleReadingSpeed()
        assertEquals(Phase.Ready, controller.state.phase)
        runUntil { voiceCalls.size == 2 }
        assertEquals(listOf("speed on wispr-rewrite", "speed 1.5"), voiceCalls)
        assertNothingRecorded()
    }

    @Test fun openingTheVoicesClosesTheMenuAndNeverRecords() {
        openMenu()
        controller.openVoices()
        assertEquals(Phase.Ready, controller.state.phase)
        assertEquals(listOf("open voices"), voiceCalls)
        assertEquals("not the start screen", 0, appOpened)
        assertNothingRecorded()
    }

    @Test fun aVoiceOrSpeedThatCouldNotBeSavedSaysSo() {
        voiceSaves = false
        for (change in listOf({ controller.chooseVoice("x") }, { controller.cycleReadingSpeed() })) {
            notices.clear()
            openMenu()
            change()
            runUntil { notices.isNotEmpty() }
            assertEquals(listOf(NoticeKind.VOICE_CHANGE_FAILED), notices)
        }
        assertTrue(source.calls.isEmpty())
    }

    @Test fun voiceChoicesOutsideTheMenuDoNothing() {
        controller.dispatch(Event.FieldFocused(1))
        controller.chooseVoice("x")
        controller.cycleReadingSpeed()
        controller.openVoices()
        assertTrue(main.poll(50, TimeUnit.MILLISECONDS) == null)
        assertTrue(voiceCalls.isEmpty())
    }

    private fun openMenu() {
        controller.dispatch(Event.FieldFocused(1))
        assertTrue(controller.onHold())
    }

    private fun assertNothingRecorded() {
        assertTrue(source.calls.isEmpty())
        assertTrue(notices.isEmpty())
        assertFalse("Recording" in phases)
    }

    @Test fun tapSpeakConfirmInserts() {
        startRecording()
        confirm()
        runUntil { controller.state.phase is Phase.Inserted }
        assertEquals("Hello there.", box.now!!.text)
        assertEquals(listOf("Ready", "Recording", "Transcribing", "Inserting", "Inserted"), phases)
        assertMicReleased()
        assertTrue(copied.isEmpty() && notices.isEmpty())
        assertTrue(fakeAi.inputs.isEmpty())
        runTimeout(900)
        assertEquals(Phase.Ready, controller.state.phase)
    }

    @Test fun tapRightAfterInsertingStartsTheNextDictation() {
        startRecording()
        confirm()
        runUntil { controller.state.phase is Phase.Inserted }
        source = FakeSource(listOf(ShortArray(800) { 1000 }))
        speech = { "Again." }
        startRecording()
        confirm()
        runUntil { controller.state.phase is Phase.Inserted }
        assertEquals("Hello there. Again.", box.now!!.text)
        runTimeout(900) // the first session's; it must not end the second
        assertTrue(controller.state.phase is Phase.Inserted)
    }

    @Test fun cancelDiscards() {
        startRecording()
        controller.dispatch(Event.Cancel)
        assertDiscarded()
    }

    @Test fun screenOffDiscards() {
        startRecording()
        controller.dispatch(Event.ScreenOff)
        assertDiscarded()
    }

    @Test fun movingToAnotherFieldDiscards() {
        startRecording()
        controller.dispatch(Event.FieldFocused(2))
        assertDiscarded()
    }

    @Test fun shutdownReleasesTheMicAndClosesTheModel() {
        startRecording()
        controller.shutdown()
        source.unblock.countDown()
        assertTrue(closed.await(2, TimeUnit.SECONDS))
        runUntil { source.calls.lastOrNull() == "release" }
        val before = phases.size
        controller.onTap()
        controller.dispatch(Event.FieldFocused(3))
        assertEquals(before, phases.size)
    }

    @Test fun twoMinutesConfirmsByItself() {
        source = FakeSource(listOf(ShortArray(800) { 1000 }), repeatLast = true)
        controller.dispatch(Event.FieldFocused(1))
        controller.onTap()
        runUntil { controller.state.phase is Phase.Inserted }
        assertEquals("Hello there.", box.now!!.text)
        assertMicReleased()
    }

    @Test fun busyMicrophone() {
        source = FakeSource(failOn = "start")
        controller.dispatch(Event.FieldFocused(1))
        controller.onTap()
        runUntil { notices.isNotEmpty() }
        assertEquals(listOf(NoticeKind.MIC_UNAVAILABLE), notices)
        assertEquals(Phase.Ready, controller.state.phase)
    }

    @Test fun nothingHeard() = assertEndsWith(NoticeKind.NOTHING_HEARD) { throw BindException.NoSpeech() }
    @Test fun engineError() = assertEndsWith(NoticeKind.TRANSCRIPTION_FAILED) { error("engine") }
    @Test fun modelDeletedMeanwhile() = assertEndsWith(NoticeKind.NEEDS_MODEL) { throw BindException.ModelNotInstalled() }

    @Test fun activeModelDeletedDuringRecordingFailsWithNeedsModel() {
        startRecording()
        runUntil { log.any { it.startsWith("load model=m1") } }
        model = null
        confirm()
        runUntil { controller.state.phase == Phase.Ready }
        assertEquals(listOf(NoticeKind.NEEDS_MODEL), notices)
        assertTrue(copied.isEmpty())
        assertEquals("", box.now!!.text)
        assertTrue(closed.await(2, TimeUnit.SECONDS))
    }

    @Test fun withoutPermissionOpensTheApp() {
        permission = false
        assertOpensApp(NoticeKind.NEEDS_MICROPHONE)
    }

    @Test fun withoutModelOpensTheApp() {
        model = null
        assertOpensApp(NoticeKind.NEEDS_MODEL)
    }

    @Test fun fieldGoneAtTheTap() {
        controller.dispatch(Event.FieldFocused(1))
        box.now = null
        controller.onTap()
        assertEquals(SessionState(), controller.state)
        assertTrue(source.calls.isEmpty())
    }

    @Test fun editedWhileSpeakingGoesToTheClipboard() {
        startRecording()
        box.now = FieldSnapshot("typed", 5, 5, false)
        confirm()
        runUntil { controller.state.phase is Phase.Fallback }
        assertEquals("typed", box.now!!.text)
        assertEquals(listOf("Hello there."), copied)
        runTimeout(60_000)
        assertEquals(Phase.Ready, controller.state.phase)
    }

    @Test fun failedCopyIsReported() {
        copyWorks = false
        startRecording()
        box.now = null
        confirm()
        runUntil { controller.state.phase is Phase.Fallback }
        assertEquals(listOf(NoticeKind.COPY_FAILED), notices)
    }

    @Test fun memoryPressureWaitsForTheDictation() {
        startRecording()
        controller.trimMemory()
        confirm()
        runUntil { controller.state.phase is Phase.Inserted }
        assertEquals("loaded once", 1, log.count { it.startsWith("load ") })
        assertEquals(1, closed.count)
        controller.trimMemory()
        assertTrue(closed.await(2, TimeUnit.SECONDS))
    }

    @Test fun logsHoldNoText() {
        startRecording()
        box.now = FieldSnapshot("draft", 5, 5, false)
        confirm()
        runUntil { controller.state.phase is Phase.Fallback }
        assertFalse(log.isEmpty())
        assertFalse(log.any { "Hello" in it || "draft" in it })
    }

    @Test fun generateRunsOffMainThreadRegeneratesWithTheSameSpeechAndUndoRestoresTheDraft() {
        box.now = FieldSnapshot("draft", 5, 5, false)
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.chooseMode(RewriteMode.Generate)
        assertTrue(source.waiting.await(2, TimeUnit.SECONDS))
        confirm()
        runUntil { controller.state.phase is Phase.AiResult }
        assertEquals("draft rewritten 1", box.now!!.text)
        assertEquals(RewriteInput(RewriteMode.Generate, "Hello there.", "draft"), fakeAi.inputs.single())
        assertFalse(fakeAi.threads.single() == Thread.currentThread().name)

        controller.regenerate()
        runUntil { controller.state.phase is Phase.AiResult && fakeAi.inputs.size == 2 }
        assertEquals("draft rewritten 2", box.now!!.text)
        assertEquals(fakeAi.inputs[0], fakeAi.inputs[1])

        controller.cycleProfile()
        runUntil { controller.state.phase is Phase.AiResult && fakeAi.inputs.size == 3 }
        assertEquals("Friendly", (controller.state.phase as Phase.AiResult).profile)
        assertEquals(fakeAi.inputs[0], fakeAi.inputs[2])

        controller.undo()
        assertEquals("draft", box.now!!.text)
        assertEquals(Phase.Ready, controller.state.phase)
    }

    @Test fun polishUsesNoFieldContextAndOfflineFallbackInsertsTheRawTranscript() {
        box.now = FieldSnapshot("existing", 8, 8, false)
        fakeAi.failure = RewriteFailure.OFFLINE
        controller.dispatch(Event.FieldFocused(1))
        controller.onHold()
        controller.chooseMode(RewriteMode.Polish)
        assertTrue(source.waiting.await(2, TimeUnit.SECONDS))
        confirm()
        runUntil { controller.state.phase is Phase.AiResult }
        assertEquals(RewriteInput(RewriteMode.Polish, "Hello there.", ""), fakeAi.inputs.single())
        assertEquals("existing hello there.", box.now!!.text)
        assertEquals(RewriteFailure.OFFLINE, (controller.state.phase as Phase.AiResult).outcome.failure)
        assertTrue((controller.state.phase as Phase.AiResult).outcome.explanation.contains("reach"))
    }

    private fun startRecording() {
        controller.dispatch(Event.FieldFocused(1))
        controller.onTap()
        assertTrue(controller.state.phase is Phase.Recording)
        assertTrue(source.waiting.await(2, TimeUnit.SECONDS))
    }

    private fun confirm() {
        controller.dispatch(Event.Confirm)
        source.unblock.countDown()
    }

    private fun assertMicReleased() = assertEquals(listOf("start", "stop", "release"), source.calls)

    private fun assertDiscarded() {
        source.unblock.countDown()
        runUntil { source.calls.lastOrNull() == "release" }
        assertMicReleased()
        assertEquals(Phase.Ready, controller.state.phase)
        assertEquals("", box.now!!.text)
        assertTrue(copied.isEmpty() && notices.isEmpty())
    }

    private fun assertEndsWith(notice: NoticeKind, engine: () -> String) {
        speech = engine
        startRecording()
        confirm()
        runUntil { controller.state.phase == Phase.Ready }
        assertEquals(listOf(notice), notices)
        assertTrue(copied.isEmpty())
        assertEquals("", box.now!!.text)
    }

    private fun assertOpensApp(notice: NoticeKind) {
        controller.dispatch(Event.FieldFocused(1))
        controller.onTap()
        assertEquals(listOf(notice), notices)
        assertEquals(1, appOpened)
        assertEquals(Phase.Ready, controller.state.phase)
        assertTrue(source.calls.isEmpty())
    }

    private fun runUntil(condition: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (!condition()) {
            check(System.nanoTime() < deadline) { "timed out in ${controller.state.phase}" }
            main.poll(10, TimeUnit.MILLISECONDS)?.invoke()
        }
    }

    private fun runTimeout(millis: Long) {
        val (delay, task) = timeouts.removeFirst()
        assertEquals(millis, delay)
        task()
    }

    private inner class FakePlatform : Platform {
        override fun focusedField() = box
        override fun hasMicPermission() = permission
        override fun openMicrophone() = source
        override fun openApp() { appOpened++ }
        override fun copy(text: String) = copyWorks.also { if (it) copied += text }
        override fun notice(kind: NoticeKind) { notices += kind }
        override fun render(state: SessionState) { phases += state.phase.javaClass.simpleName }
        override fun showLevel(level: Float) = Unit
        override fun profileChosen(choice: AiProfileChoice) { chosen += choice }
        override fun activateModel(id: String): String? {
            activated += id
            return "Model two"
        }
        override fun modelChosen(name: String) { modelsChosen += name }
        override fun activateVoice(id: String): String? {
            voiceCalls += "activate $id on ${Thread.currentThread().name}"
            return "Voice two".takeIf { voiceSaves }
        }
        override fun voiceChosen(name: String) { voiceCalls += "chose $name" }
        override fun nextReadingSpeed(): Float? {
            voiceCalls += "speed on ${Thread.currentThread().name}"
            return 1.5f.takeIf { voiceSaves }
        }
        override fun readingSpeedChosen(speed: Float) { voiceCalls += "speed $speed" }
        override fun openVoices() { voiceCalls += "open voices" }
        override fun post(task: () -> Unit) { main += task }
        override fun log(line: String) { log += line }

        /** The inserter's short checks run at once; the phase timeouts wait for [runTimeout]. */
        override fun schedule(delayMillis: Long, task: () -> Unit) {
            if (delayMillis < 900) main += task else timeouts += delayMillis to task
        }
    }

    private inner class FakeEngine : SpeechEngine {
        override val modelId = "m1"
        override fun transcribe(pcm16: ByteArray) = speech()
        override fun close() = closed.countDown()
    }

    private class FakeAi : AiRewriter {
        val inputs = CopyOnWriteArrayList<RewriteInput>()
        val threads = CopyOnWriteArrayList<String>()
        var failure: RewriteFailure? = null
        @Volatile var enabled = true
        @Volatile var active = "office"
        private val all = listOf(AiProfileChoice("office", "Office", "#6a48ff"), AiProfileChoice("friendly", "Friendly", "#53e0a4"))
        override fun profiles() = if (enabled) AiProfiles(active, all) else null
        override fun setActive(id: String) = all.firstOrNull { it.id == id }?.also { active = it.id }
        override fun activeProfileName() = "Office"
        override fun cycleProfile() = "Friendly"
        override fun rewrite(input: RewriteInput): String {
            inputs += input
            threads += Thread.currentThread().name
            failure?.let { throw RewriteException(it) }
            return "rewritten ${inputs.size}"
        }
    }

    private class TextBox : FieldAccess {
        var now: FieldSnapshot? = FieldSnapshot("", 0, 0, false)
        override fun snapshot() = now?.copy()
        override fun commitText(text: String): Boolean {
            val field = now!!
            val caret = field.selStart + text.length
            now = FieldSnapshot(field.text.replaceRange(field.selStart, field.selEnd, text), caret, caret, false)
            return true
        }
        override fun setText(full: String, cursorUtf16: Int): Boolean {
            now = FieldSnapshot(full, cursorUtf16, cursorUtf16, false)
            return true
        }
    }
}
