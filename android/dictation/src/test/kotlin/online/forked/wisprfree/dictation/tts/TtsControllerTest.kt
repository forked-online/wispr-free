package online.forked.wisprfree.dictation.tts

import android.media.AudioManager
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.core.SpeakerChoice
import online.forked.wisprfree.core.TtsSettings
import online.forked.wisprfree.core.TtsSettingsPatch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Sentences are the texts' parts between "|"; the fake voice's audio is the sentence itself. */
class TtsControllerTest {
    private val main = MainQueue()
    private val scheduler = FakeTtsScheduler()
    private val loads = CopyOnWriteArrayList<String>()
    private val closes = CopyOnWriteArrayList<String>()
    private val synthesized = CopyOnWriteArrayList<String>()
    private val lines = CopyOnWriteArrayList<String>()
    private val states = mutableListOf<TtsState>()
    private var saved = TtsSettings(1f, true, emptyMap())
    private val patches = mutableListOf<TtsSettingsPatch>()
    private var numSpeakers = 10
    private var saveFails = false
    private var released = 0
    @Volatile private var active: String? = "v1"
    @Volatile private var onLoad: () -> Unit = {}
    @Volatile private var onSynthesize: (String) -> Unit = {}
    private val player = FakePlayer()
    private val focus = FakeFocus()
    private val holder = TtsEngineHolder(TtsSource({ active }, ::load), main, { released++ }, lines::add, scheduler)
    private val controller = TtsController(holder, player, focus, FakePlatform())

    private val host = FakeHost()
    private val requests = TtsRequests(controller, host)

    @After fun tearDown() = controller.shutdown()

    @Test fun readsEverySentenceThenGoesIdle() {
        assertTrue(controller.speakNow("a|b"))
        assertEquals(TtsState.Loading("Voice v1"), controller.state)
        playing("a")
        assertEquals(
            TtsState.Speaking("v1", "Voice v1", 0, 2, 0, 1f, 0, 10, true),
            controller.state,
        )
        player.finish()
        playing("b")
        assertEquals(1, speaking().sentenceIndex)
        player.finish()
        assertEquals(TtsState.Idle, controller.state)
        assertFalse(focus.held)
        assertNull(player.now)
        assertEquals(listOf("a", "b"), player.heard)
    }

    @Test fun preparesTheNextSentenceWhileOneIsPlaying() {
        controller.speakNow("a|b|c")
        playing("a")
        main.runUntil("b is ready") { "b" in synthesized.map { it.substringBefore(' ') } }
        settle()
        assertEquals("only one ahead", 2, synthesized.size)
        player.finish()
        assertEquals("no wait between sentences", "b", player.now)
    }

    @Test fun speakNowReplacesTheTextInMidSentence() {
        controller.speakNow("a|b")
        playing("a")
        val oldDone = player.done!!
        controller.speakNow("x|y")
        assertNull("the old audio stops at once", player.now)
        playing("x")
        assertEquals(0, speaking().sentenceIndex)
        oldDone(true) // a late report of the audio that was cut
        settle()
        assertEquals("x", player.now)
        assertEquals(0, speaking().sentenceIndex)
        player.finish()
        playing("y")
    }

    @Test fun speakNowDropsASentenceStillBeingSynthesized() {
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        onSynthesize = { if (it == "old") { started.countDown(); finish.await() } }
        controller.speakNow("old")
        assertTrue(started.await(2, TimeUnit.SECONDS))
        controller.speakNow("new")
        finish.countDown()
        playing("new")
        assertFalse("old" in player.heard)
    }

    @Test fun speakNowKeepsWaitingTexts() {
        controller.speakNow("a")
        controller.enqueue("q")
        playing("a")
        controller.speakNow("x")
        playing("x")
        assertEquals(1, speaking().queueSize)
        player.finish()
        playing("q")
    }

    @Test fun nothingToSpeakLeavesPlaybackAlone() {
        controller.speakNow("a")
        playing("a")
        assertFalse(controller.speakNow("  "))
        assertFalse(controller.speakNow("|"))
        assertEquals(EnqueueResult.Empty, controller.enqueue(" "))
        assertEquals("a", player.now)
    }

    @Test fun enqueuedTextsPlayInOrder() {
        assertEquals(EnqueueResult.Enqueued(0), controller.enqueue("a"))
        playing("a")
        assertEquals(EnqueueResult.Enqueued(1), controller.enqueue("b"))
        assertEquals(EnqueueResult.Enqueued(2), controller.enqueue("c"))
        assertEquals(2, speaking().queueSize)
        player.finish()
        playing("b")
        assertEquals(1, speaking().queueSize)
        player.finish()
        playing("c")
        player.finish()
        assertEquals(TtsState.Idle, controller.state)
    }

    @Test fun aFullQueueRefusesAndPlaybackGoesOn() {
        controller.speakNow("a")
        playing("a")
        repeat(20) { assertEquals(EnqueueResult.Enqueued(it + 1), controller.enqueue("q$it")) }
        assertEquals(EnqueueResult.QueueFull, controller.enqueue("too many"))
        assertEquals("a", player.now)
        assertEquals(20, speaking().queueSize)
    }

    @Test fun pauseAndResumeContinueTheSameSentence() {
        controller.speakNow("a|b")
        playing("a")
        controller.pause()
        assertTrue(player.paused)
        assertFalse(focus.held)
        val paused = controller.state as TtsState.Paused
        assertEquals(0, paused.at.sentenceIndex)
        controller.togglePlayPause()
        assertFalse(player.paused)
        assertTrue(focus.held)
        assertEquals("a", player.now)
        assertTrue(controller.state is TtsState.Speaking)
        controller.togglePlayPause()
        assertTrue(controller.state is TtsState.Paused)
    }

    @Test fun pausingBeforeTheFirstSoundHoldsItBack() {
        controller.speakNow("a")
        controller.pause()
        settle()
        assertNull(player.now)
        assertTrue(controller.state is TtsState.Paused)
        controller.resume()
        playing("a")
    }

    @Test fun aLongPauseFreesTheVoiceAndResumeLoadsItAgain() {
        controller.speakNow("a|b|c")
        playing("a")
        controller.pause()
        settle()
        scheduler.advanceBy(10_000)
        main.runUntil("release") { released == 1 }
        assertEquals(listOf("v1"), closes)
        assertTrue(controller.state is TtsState.Paused)
        controller.resume()
        player.finish()
        playing("b")
        player.finish()
        playing("c")
        assertEquals(listOf("v1", "v1"), loads)
    }

    @Test fun skipSentenceMovesOnAndEndsAfterTheLast() {
        controller.speakNow("a|b")
        playing("a")
        controller.skipSentence()
        playing("b")
        assertEquals(1, speaking().sentenceIndex)
        controller.skipSentence()
        assertEquals(TtsState.Idle, controller.state)
        assertEquals(emptyList<String>(), player.heard)
    }

    @Test fun skipNextGoesToTheNextTextOrStops() {
        controller.speakNow("a|b")
        controller.enqueue("q")
        playing("a")
        controller.skipNext()
        playing("q")
        controller.skipNext()
        assertEquals(TtsState.Idle, controller.state)
        assertNull(player.now)
    }

    /** What earbuds and the notification send: the next text when one waits, else the next sentence. */
    @Test fun nextPrefersAWaitingText() {
        controller.speakNow("a|b")
        playing("a")
        controller.next()
        playing("b")
        controller.enqueue("q")
        controller.next()
        playing("q")
    }

    @Test fun skippingWhilePausedStaysPaused() {
        controller.speakNow("a|b")
        controller.enqueue("q")
        playing("a")
        controller.pause()
        controller.skipSentence()
        assertEquals(1, (controller.state as TtsState.Paused).at.sentenceIndex)
        controller.skipNext()
        settle()
        assertNull(player.now)
        assertTrue(controller.state is TtsState.Paused)
        controller.resume()
        playing("q")
    }

    @Test fun stopEndsEverythingAndFreesTheVoiceTenSecondsLater() {
        controller.speakNow("a|b")
        controller.enqueue("q")
        playing("a")
        controller.stop()
        assertEquals(TtsState.Idle, controller.state)
        assertNull(player.now)
        assertFalse(focus.held)
        settle()
        scheduler.advanceBy(9_999)
        settle()
        assertEquals(emptyList<String>(), closes)
        scheduler.advanceBy(1)
        main.runUntil("release") { released == 1 }
        assertEquals(listOf("v1"), closes)
        controller.resume()
        controller.skipSentence()
        controller.skipNext()
        assertEquals("nothing left to resume", TtsState.Idle, controller.state)
    }

    @Test fun aSpeedOrVoiceChangeIsHeardInTheNextSentence() {
        controller.speakNow("a|b|c")
        playing("a")
        main.runUntil("b was prepared") { "b 1.0 sid=0" in synthesized }
        settle()
        controller.setSpeed(1.5f)
        controller.setSpeaker(4)
        assertEquals("a", player.now)
        assertEquals(1.5f, speaking().speed)
        assertEquals(4, speaking().speakerId)
        assertEquals(TtsSettings(1.5f, true, mapOf("v1" to 4)), saved)
        main.runUntil("b again") { "b 1.5 sid=4" in synthesized }
        settle()
        player.finish()
        playing("b")
        assertEquals("b 1.5 sid=4", player.audio)
    }

    @Test fun aSpeakerTheVoiceDoesNotHaveIsRefused() {
        controller.speakNow("a")
        playing("a")
        controller.setSpeaker(10)
        controller.setSpeaker(-1)
        assertEquals(0, speaking().speakerId)
        assertEquals(emptyMap<String, Int>(), saved.speakers)
    }

    @Test fun rawTextTakesOverFromTheNextSentence() {
        // Cleaned, "~" is dropped; raw, every "~" is a sentence of its own.
        controller.speakNow("a|b|~|~")
        playing("a")
        assertEquals(2, speaking().sentenceCount)
        controller.setCleanMarkdown(false)
        assertEquals("a", player.now)
        assertEquals(4, speaking().sentenceCount)
        assertFalse(speaking().cleanMarkdown)
        assertFalse(saved.cleanMarkdown)
        player.finish()
        main.runUntil("goes on") { player.now != null }
        // Halfway through before, halfway through after.
        assertEquals(2, speaking().sentenceIndex)
        assertEquals("~", player.now)
    }

    @Test fun settingsStillApplyWhenSavingFails() {
        saveFails = true
        controller.speakNow("a|b")
        playing("a")
        controller.setSpeed(2f)
        assertEquals(2f, speaking().speed)
        player.finish()
        playing("b")
        assertEquals("b 2.0 sid=0", player.audio)
    }

    @Test fun aCallPausesAndTheEndOfTheCallResumes() {
        controller.speakNow("a")
        playing("a")
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        assertTrue(player.paused)
        assertTrue(controller.state is TtsState.Paused)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        assertFalse(player.paused)
        assertTrue(controller.state is TtsState.Speaking)
    }

    @Test fun regainedFocusDoesNotUndoAPauseByTheUser() {
        controller.speakNow("a")
        playing("a")
        controller.pause()
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        assertTrue(player.paused)
        controller.resume()
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        controller.pause()
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        assertTrue("paused by the user during the call", player.paused)
    }

    @Test fun aNavigationPromptOnlyLowersTheVolume() {
        controller.speakNow("a")
        playing("a")
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        assertTrue(player.ducked)
        assertTrue(controller.state is TtsState.Speaking)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        assertFalse(player.ducked)
    }

    @Test fun anotherPlayerStopsUsForGood() {
        controller.speakNow("a")
        controller.enqueue("q")
        playing("a")
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS)
        assertEquals(TtsState.Idle, controller.state)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        settle()
        assertNull(player.now)
    }

    @Test fun duringACallItWaitsPausedInsteadOfTalkingOverIt() {
        focus.granted = false
        controller.speakNow("a")
        settle()
        assertTrue(controller.state is TtsState.Paused)
        assertNull(player.now)
        controller.resume()
        assertTrue(controller.state is TtsState.Paused)
        focus.granted = true
        controller.resume()
        playing("a")
    }

    @Test fun unpluggedEarbudsPauseAtOnce() {
        controller.speakNow("a")
        playing("a")
        controller.onBecomingNoisy()
        assertTrue(player.paused)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        assertTrue("never resumes through the phone speaker by itself", player.paused)
    }

    /** Otherwise the end of the call would read aloud through the phone's speaker. */
    @Test fun earbudsUnpluggedDuringACallKeepItPausedAfterTheCall() {
        controller.speakNow("a")
        playing("a")
        assertTrue(controller.state.needsNoiseWarning)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        assertTrue((controller.state as TtsState.Paused).resumesByItself)
        assertTrue("still listens for unplugging", controller.state.needsNoiseWarning)
        controller.onBecomingNoisy()
        assertFalse((controller.state as TtsState.Paused).resumesByItself)
        assertFalse(controller.state.needsNoiseWarning)
        controller.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN)
        settle()
        assertTrue(player.paused)
        assertTrue(controller.state is TtsState.Paused)
        controller.resume()
        assertTrue("the user can still go on", controller.state is TtsState.Speaking)
    }

    @Test fun withoutForegroundNothingIsReadAndTheIdleServiceEnds() {
        host.allowed = false
        requests.speak("a")
        settle()
        assertEquals(TtsState.Error(TtsProblem.START_FAILED), controller.state)
        assertNull(player.now)
        assertEquals(emptyList<String>(), loads)
        assertFalse(focus.held)
        assertEquals(listOf(TtsNotice.StartFailed), host.notices)
        assertEquals(1, host.finished)
        requests.enqueue("a")
        assertEquals(TtsState.Error(TtsProblem.START_FAILED), controller.state)
        assertEquals(2, host.finished)

        host.allowed = true
        requests.speak("a")
        playing("a")
        assertEquals(2, host.finished)
    }

    @Test fun aRefusedRequestLeavesWhatIsBeingReadAlone() {
        requests.speak("a")
        playing("a")
        host.allowed = false
        requests.speak("x")
        requests.enqueue("y")
        assertEquals("a", player.now)
        assertEquals(0, speaking().queueSize)
        assertEquals(listOf(TtsNotice.StartFailed, TtsNotice.StartFailed), host.notices)
        assertEquals(0, host.finished)
    }

    @Test fun requestsTellTheUserWhatHappened() {
        requests.speak("|")
        assertEquals(1, host.finished)
        requests.enqueue("a")
        requests.enqueue("b")
        requests.enqueue(" ")
        repeat(19) { controller.enqueue("q$it") }
        requests.enqueue("too many")
        assertEquals(1, host.finished)
        controller.stop()
        active = null
        requests.enqueue("a")
        assertEquals(2, host.finished)
        assertEquals(
            listOf(
                TtsNotice.NothingToSpeak, TtsNotice.ReadingNow, TtsNotice.Queued(1),
                TtsNotice.NothingToSpeak, TtsNotice.QueueFull, TtsNotice.NoVoice,
            ),
            host.notices,
        )
    }

    @Test fun shutdownFreesTheVoiceAndTheFocusEvenWhenThePlayerThrows() {
        controller.speakNow("a")
        playing("a")
        player.broken = true
        controller.shutdown()
        assertFalse(focus.held)
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
        while (closes.isEmpty() && System.nanoTime() < deadline) Thread.sleep(5)
        assertEquals(listOf("v1"), closes)
        player.broken = false
    }

    @Test fun cleanUpRunsEveryStepAndLogsTheFailures() {
        val ran = mutableListOf<Int>()
        cleanUp(lines::add, { ran += 1; error("secret") }, { ran += 2 }, { error("again") }, { ran += 3 })
        assertEquals(listOf(1, 2, 3), ran)
        assertEquals(2, lines.count { "IllegalStateException" in it })
        assertFalse(lines.any { "secret" in it })
    }

    @Test fun noVoiceIsSaidPlainlyAndCanBeFixed() {
        active = null
        assertTrue(controller.speakNow("a"))
        assertEquals(TtsState.NoModel, controller.state)
        assertFalse(focus.held)
        active = "v1"
        controller.speakNow("a")
        playing("a")
    }

    @Test fun aVoiceDeletedDuringPlaybackEndsIt() {
        controller.speakNow("a|b|c")
        playing("a")
        main.runUntil("b is ready") { synthesized.size == 2 }
        settle()
        active = null
        player.finish()
        main.runUntil("no voice") { controller.state == TtsState.NoModel }
        assertNull(player.now)
        assertFalse(focus.held)
    }

    @Test fun failuresEndPlaybackAndTheNextTextWorks() {
        onLoad = { error("broken") }
        controller.speakNow("a")
        controller.enqueue("q")
        main.runUntil("error") { controller.state is TtsState.Error }
        assertEquals(TtsState.Error(TtsProblem.VOICE_FAILED), controller.state)
        assertFalse(focus.held)
        onLoad = {}
        controller.speakNow("a")
        playing("a")
        player.finish(ok = false)
        assertEquals(TtsState.Error(TtsProblem.AUDIO_FAILED), controller.state)
        settle()
        scheduler.advanceBy(10_000)
        main.runUntil("release") { released == 1 }
    }

    @Test fun neverPrintsWhatIsRead() {
        controller.speakNow("secret one|secret two")
        controller.enqueue("secret three")
        playing("secret one")
        controller.setSpeed(2f)
        player.finish()
        playing("secret two")
        controller.stop()
        settle()
        assertFalse((lines + states.map { it.toString() }).any { "secret" in it })
        assertFalse("secret" in controller.toString())
    }

    /** The app and the hold menu write the same file from other processes. */
    @Test fun aChangeKeepsWhatWasSavedElsewhereMeanwhile() {
        controller.speakNow("a|b")
        playing("a")
        saved = saved.copy(speed = 2f, speakers = mapOf("other" to 5))
        controller.setSpeaker(3)
        assertEquals(TtsSettings(2f, true, mapOf("other" to 5, "v1" to 3)), saved)
        saved = saved.copy(cleanMarkdown = false)
        controller.setSpeed(1.5f)
        assertEquals(TtsSettings(1.5f, false, mapOf("other" to 5, "v1" to 3)), saved)
        assertTrue("what is read stays as it was prepared", speaking().cleanMarkdown)
    }

    @Test fun aChangeSavesOnlyTheSettingThatWasTapped() {
        controller.speakNow("a|b")
        playing("a")
        controller.setSpeed(1.5f)
        controller.setSpeaker(3)
        controller.setCleanMarkdown(false)
        assertEquals(
            listOf(
                TtsSettingsPatch(speed = 1.5f),
                TtsSettingsPatch(speaker = SpeakerChoice("v1", 3)),
                TtsSettingsPatch(cleanMarkdown = false),
            ),
            patches,
        )
    }

    /** An imported voice can claim any number of speakers. */
    @Test fun anAbsurdNumberOfSpeakersIsCut() {
        for ((claimed, used) in listOf(1_000_000 to 256, Int.MAX_VALUE to 256, 0 to 1, -5 to 1)) {
            numSpeakers = claimed
            active = "claims $claimed"
            controller.speakNow("a$claimed")
            playing("a$claimed")
            assertEquals(used, speaking().numSpeakers)
            controller.setSpeaker(256)
            assertTrue(patches.isEmpty())
        }
    }

    @Test fun theSpeedChipCyclesAndRecoversFromAnyOtherSpeed() {
        assertEquals(
            listOf(1.25f, 1.5f, 1.75f, 2f, 1f),
            generateSequence(1f, ::nextSpeed).drop(1).take(5).toList(),
        )
        assertEquals(1f, nextSpeed(0.5f))
        assertEquals(1f, nextSpeed(2.5f))
        assertEquals(listOf("1.0", "1.25", "2.0"), listOf(1f, 1.25f, 2f).map(::speedText))
    }

    private fun speaking() = controller.state as TtsState.Speaking

    private fun playing(sentence: String) = main.runUntil("playing $sentence") { player.now == sentence }

    /** Lets the worker and the main thread finish what they were asked so far. */
    private fun settle() {
        val done = CountDownLatch(1)
        holder.synthesize("", 1f, { 0 }, { done.countDown(); false }) {}
        assertTrue(done.await(2, TimeUnit.SECONDS))
        main.runPending()
    }

    private fun load(id: String): SpeechSynthesizer {
        onLoad()
        loads += id
        return object : SpeechSynthesizer {
            override val modelId = id
            override val sampleRate = 24_000
            override val numSpeakers = this@TtsControllerTest.numSpeakers
            override fun synthesizePcm16(text: String, speed: Float, sid: Int): ByteArray {
                onSynthesize(text)
                synthesized += "$text $speed sid=$sid"
                return "$text $speed sid=$sid".toByteArray()
            }
            override fun close() { closes += id }
        }
    }

    private class FakePlayer : SpeechPlayer {
        var audio: String? = null
        var done: ((Boolean) -> Unit)? = null
        var paused = false
        var ducked = false
        var broken = false
        val heard = mutableListOf<String>()
        val now get() = audio?.replace(Regex(" \\S+ sid=\\d+$"), "")

        override fun play(pcm16: ByteArray, sampleRate: Int, done: (Boolean) -> Unit) {
            check(audio == null) { "two sentences at once" }
            audio = String(pcm16)
            this.done = done
        }
        override fun pause() { paused = true }
        override fun resume() { paused = false }
        override fun stop() {
            if (broken) error("stop")
            audio = null
            done = null
            paused = false
        }
        override fun duck(on: Boolean) { ducked = on }
        override fun shutdown() = stop()

        fun finish(ok: Boolean = true) {
            val report = done!!
            if (ok) heard += now!!
            audio = null
            done = null
            report(ok)
        }
    }

    private class FakeFocus : AudioFocus {
        var granted = true
        var held = false
        override fun request() = granted.also { held = it }
        override fun abandon() { held = false }
    }

    private class FakeHost : TtsRequests.Host {
        var allowed = true
        var finished = 0
        val notices = mutableListOf<TtsNotice>()
        override fun promoteToForeground() = allowed
        override fun tell(notice: TtsNotice) { notices += notice }
        override fun finish() { finished++ }
    }

    private inner class FakePlatform : TtsPlatform {
        override fun prepare(text: String, cleanMarkdown: Boolean) =
            text.split('|').filter { it.isNotBlank() && !(cleanMarkdown && it == "~") }
        override fun activeVoice() = active?.let { Voice(it, "Voice $it") }
        override fun loadSettings() = saved
        /** As `update_tts_settings` in Rust, which has its own tests. */
        override fun updateSettings(patch: TtsSettingsPatch) {
            if (saveFails) error("disk full")
            patches += patch
            patch.speed?.let { saved = saved.copy(speed = it) }
            patch.cleanMarkdown?.let { saved = saved.copy(cleanMarkdown = it) }
            patch.speaker?.let { saved = saved.copy(speakers = saved.speakers + (it.modelId to it.speaker)) }
        }
        override fun render(state: TtsState) { states += state }
        override fun log(line: String) { lines += line }
    }
}
