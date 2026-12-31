package online.forked.wisprfree.dictation.service

import android.Manifest
import android.accessibilityservice.AccessibilityService
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Toast
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.capture.AndroidPcmSource
import online.forked.wisprfree.dictation.engine.EngineHolder
import online.forked.wisprfree.dictation.engine.engineSource
import online.forked.wisprfree.dictation.engine.modelsRoot
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.activateModel as activateInstalledModel
import online.forked.wisprfree.core.activateTtsModel
import online.forked.wisprfree.core.installedModels
import online.forked.wisprfree.core.installedTtsModels
import online.forked.wisprfree.core.TtsSettingsPatch
import online.forked.wisprfree.core.ttsModelSpeakers
import online.forked.wisprfree.core.ttsSettings
import online.forked.wisprfree.core.updateTtsSettings
import online.forked.wisprfree.dictation.tts.EXTRA_OPEN_TAB
import online.forked.wisprfree.dictation.tts.OPEN_TAB_VOICES
import online.forked.wisprfree.dictation.tts.nextSpeed
import online.forked.wisprfree.dictation.tts.savedSpeaker
import online.forked.wisprfree.dictation.tts.speakerText
import online.forked.wisprfree.dictation.tts.speedText
import online.forked.wisprfree.dictation.ui.VoiceChoice
import online.forked.wisprfree.dictation.ui.ModelChoice
import online.forked.wisprfree.dictation.insertion.AccessibilityField
import online.forked.wisprfree.dictation.insertion.copyTranscript
import online.forked.wisprfree.dictation.session.DictationController
import online.forked.wisprfree.dictation.session.Event
import online.forked.wisprfree.dictation.session.NoticeKind
import online.forked.wisprfree.dictation.session.AiProfileChoice
import online.forked.wisprfree.dictation.session.AndroidAiRewriter
import online.forked.wisprfree.dictation.session.RewriteMode
import online.forked.wisprfree.dictation.session.Phase
import online.forked.wisprfree.dictation.session.Platform
import online.forked.wisprfree.dictation.session.SessionState
import online.forked.wisprfree.dictation.ui.OverlayWindow
import online.forked.wisprfree.dictation.ui.overlayFor

/** Connects Android to [DictationController]. Log phases and timings, never content or app names. */
class DictationAccessibilityService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val evaluateFocus = Runnable { updateFocus() }
    private val grace = FocusLossGrace()
    private var focusedNode: AccessibilityNodeInfo? = null
    private var nextFieldId = 0L
    private var controller: DictationController? = null
    private var overlay: OverlayWindow? = null
    private val ai by lazy { AndroidAiRewriter(this) }

    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            controller?.dispatch(Event.ScreenOff)
        }
    }

    override fun onServiceConnected() {
        if (controller != null) return
        val source = engineSource(this)
        val engine = EngineHolder(
            activeModel = source.activeModel,
            load = source.load,
            callbacks = { handler.post(it) },
            log = ::log,
        )
        controller = DictationController(AndroidPlatform(), engine, ai)
        overlay = OverlayWindow(this, OverlayActions())
        registerReceiver(screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), RECEIVER_NOT_EXPORTED)
        log("service connected")
        handler.post(evaluateFocus)
    }

    /** Events only say that something changed; the focused field is always looked up afresh. */
    override fun onAccessibilityEvent(event: AccessibilityEvent?) = evaluateFocusIn(FOCUS_COALESCE_MILLIS)

    private fun evaluateFocusIn(delayMillis: Long) {
        handler.removeCallbacks(evaluateFocus)
        handler.postDelayed(evaluateFocus, delayMillis)
    }

    private fun updateFocus() {
        val controller = controller ?: return
        // Refreshed, because without an event Android's cached answer can be out of date.
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.refresh() && it.isFocused }
        if (node == null && controller.state.phase is Phase.Recording && !grace.missing(SystemClock.uptimeMillis())) {
            evaluateFocusIn(FOCUS_RECHECK_MILLIS)
            return
        }
        grace.found()
        if (node != null && isEligible(mapField(node, packageName))) {
            if (node != focusedNode) nextFieldId++
            focusedNode = node
            controller.dispatch(Event.FieldFocused(nextFieldId))
            // Android 14+ sends no event when focus moves to a sensitive field, so keep looking.
            evaluateFocusIn(FOCUS_POLL_MILLIS)
        } else {
            focusedNode = null
            controller.dispatch(Event.FieldLost)
        }
    }

    /** Asks to stop spoken feedback. There is none, and a recording must not be lost over it. */
    override fun onInterrupt() = Unit

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        overlay?.place()
    }

    @Suppress("DEPRECATION") // Android 14+ no longer sends the RUNNING levels; 13 does.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // Not UI_HIDDEN: that comes whenever the bubble hides.
        if (level == TRIM_MEMORY_RUNNING_LOW || level == TRIM_MEMORY_RUNNING_CRITICAL || level >= TRIM_MEMORY_BACKGROUND) {
            controller?.trimMemory()
        }
    }

    override fun onUnbind(intent: Intent?): Boolean {
        stop()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        stop()
        super.onDestroy()
    }

    private fun stop() {
        val running = controller ?: return
        running.shutdown()
        controller = null
        overlay?.remove()
        overlay = null
        focusedNode = null
        unregisterReceiver(screenOff)
        handler.removeCallbacksAndMessages(null)
        log("service stopped")
    }

    private fun log(line: String) {
        Log.i("WisprFree", line)
    }

    private inner class AndroidPlatform : Platform {
        private val service = this@DictationAccessibilityService
        private val root = modelsRoot(service).path

        override fun focusedField() = focusedNode?.let { AccessibilityField(service, it) }
        override fun hasMicPermission() =
            checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        override fun openMicrophone() = AndroidPcmSource()
        override fun copy(text: String) = copyTranscript(service, text)
        override fun showLevel(level: Float) { overlay?.showLevel(level) }
        override fun post(task: () -> Unit) { handler.post(task) }
        override fun schedule(delayMillis: Long, task: () -> Unit) { handler.postDelayed(task, delayMillis) }
        override fun log(line: String) = service.log(line)

        override fun openApp() = launchApp {}

        private fun launchApp(prepare: Intent.() -> Unit) {
            val intent = packageManager.getLaunchIntentForPackage(packageName) ?: return log("app has no launcher")
            startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).apply(prepare))
        }

        override fun notice(kind: NoticeKind) {
            val text = when (kind) {
                NoticeKind.NEEDS_MICROPHONE -> R.string.notice_needs_microphone
                NoticeKind.NEEDS_MODEL -> R.string.notice_needs_model
                NoticeKind.MODEL_SWITCH_FAILED -> R.string.notice_model_switch_failed
                NoticeKind.VOICE_CHANGE_FAILED -> R.string.notice_voice_change_failed
                NoticeKind.MIC_UNAVAILABLE -> R.string.notice_microphone_unavailable
                NoticeKind.NOTHING_HEARD -> R.string.notice_nothing_heard
                NoticeKind.TRANSCRIPTION_FAILED -> R.string.notice_transcription_failed
                NoticeKind.COPY_FAILED -> R.string.notice_copy_failed
            }
            Toast.makeText(service, text, Toast.LENGTH_LONG).show()
        }

        override fun profileChosen(choice: AiProfileChoice) {
            Toast.makeText(service, getString(R.string.notice_profile, choice.name), Toast.LENGTH_SHORT).show()
        }

        override fun activateModel(id: String): String? = try {
            activateInstalledModel(modelsRoot(service).path, id)
            installedModels(modelsRoot(service).path).firstOrNull { it.id == id }?.name ?: id
        } catch (error: BindException) {
            log("model select error=${error.javaClass.simpleName}")
            null
        }

        override fun modelChosen(name: String) {
            Toast.makeText(service, getString(R.string.notice_model, name), Toast.LENGTH_SHORT).show()
        }

        override fun activateVoice(id: String): String? = changeVoice {
            activateTtsModel(root, id)
            installedTtsModels(root).firstOrNull { it.id == id }?.name ?: id
        }

        override fun voiceChosen(name: String) {
            Toast.makeText(service, getString(R.string.notice_voice, name), Toast.LENGTH_SHORT).show()
        }

        override fun nextReadingSpeed(): Float? = changeVoice {
            updateTtsSettings(root, TtsSettingsPatch(speed = nextSpeed(ttsSettings(root).speed))).speed
        }

        override fun readingSpeedChosen(speed: Float) {
            Toast.makeText(service, getString(R.string.notice_reading_speed, speedText(speed)), Toast.LENGTH_SHORT).show()
        }

        private fun <T> changeVoice(change: () -> T): T? = try {
            change()
        } catch (error: BindException) {
            log("voice change error=${error.javaClass.simpleName}")
            null
        }

        override fun openVoices() = launchApp { putExtra(EXTRA_OPEN_TAB, OPEN_TAB_VOICES) }

        override fun render(state: SessionState) {
            log("phase=${state.phase.javaClass.simpleName}")
            overlay?.render(overlayFor(state))
        }
    }

    private inner class OverlayActions : OverlayWindow.Actions {
        override fun start() { controller?.onTap() }
        override fun hold() = controller?.onHold() ?: false
        override fun chooseMode(mode: RewriteMode) { controller?.chooseMode(mode) }
        override fun closeMenu() { controller?.closeMenu() }
        override fun profiles() = ai.profiles()
        override fun chooseProfile(id: String) { controller?.chooseProfile(id) }
        override fun openPickerApp() { controller?.openPickerApp() }
        override fun models() = installedModels(modelsRoot(this@DictationAccessibilityService).path).map {
            val measuredMs = it.measuredMs?.toLong()?.takeIf { ms -> ms >= 0 }
            ModelChoice(it.id, it.name, it.icon, it.testing, measuredMs, it.active)
        }
        override fun chooseModel(id: String) { controller?.chooseModel(id) }
        override fun voices(): List<VoiceChoice> {
            val root = modelsRoot(this@DictationAccessibilityService).path
            val speakers = ttsSettings(root).speakers
            return installedTtsModels(root).map {
                val speaker = savedSpeaker(ttsModelSpeakers(root, it.id), speakers[it.id])
                VoiceChoice(it.id, it.name, speaker?.let(::speakerText).orEmpty(), it.active)
            }
        }
        override fun readingSpeed() = ttsSettings(modelsRoot(this@DictationAccessibilityService).path).speed
        override fun chooseVoice(id: String) { controller?.chooseVoice(id) }
        override fun cycleReadingSpeed() { controller?.cycleReadingSpeed() }
        override fun openVoices() { controller?.openVoices() }
        override fun confirm() { controller?.dispatch(Event.Confirm) }
        override fun cancel() { controller?.dispatch(Event.Cancel) }
        override fun close() { controller?.dispatch(Event.DismissFallback) }
        override fun regenerate() { controller?.regenerate() }
        override fun undo() { controller?.undo() }
        override fun cycleProfile() { controller?.cycleProfile() }
        override fun dismissResult() { controller?.dismissResult() }
        override fun copyAgain(text: String) {
            if (!copyTranscript(this@DictationAccessibilityService, text)) AndroidPlatform().notice(NoticeKind.COPY_FAILED)
        }
    }

    private companion object {
        const val FOCUS_COALESCE_MILLIS = 60L
        const val FOCUS_RECHECK_MILLIS = 100L
        const val FOCUS_POLL_MILLIS = 500L
    }
}
