package online.forked.wisprfree.dictation.tts

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.IBinder
import android.util.Log
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.widget.Button
import android.widget.ImageButton
import android.widget.PopupMenu
import android.widget.TextView
import android.widget.Toast
import kotlin.math.abs
import online.forked.wisprfree.core.TtsSpeaker
import online.forked.wisprfree.core.activeTtsModel
import online.forked.wisprfree.core.prepareTtsSentences
import online.forked.wisprfree.core.ttsModelSpeakers
import online.forked.wisprfree.core.ttsSettings
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.engine.modelsRoot

/** Read by the app's MainActivity: the Models tab to open. */
const val EXTRA_OPEN_TAB = "openTab"
const val OPEN_TAB_VOICES = "tts"

enum class SpeakRequest { SPEAK_SELECTION, SPEAK_SHARED, QUEUE_SHARED, SHOW_PLAYER }

/**
 * What an intent asks for; null when the manifest doesn't offer it. Any app can start
 * `SpeakActivity` and `QueueActivity` by name, with whatever action and type it likes.
 */
fun speakRequest(component: String?, action: String?, type: String?): SpeakRequest? = when {
    component == SpeakActivity.PLAYER -> SpeakRequest.SHOW_PLAYER // not exported, so only we can
    type != "text/plain" -> null
    component == SpeakActivity::class.java.name && action == Intent.ACTION_PROCESS_TEXT -> SpeakRequest.SPEAK_SELECTION
    component == SpeakActivity::class.java.name && action == Intent.ACTION_SEND -> SpeakRequest.SPEAK_SHARED
    component == SpeakActivity.QUEUE && action == Intent.ACTION_SEND -> SpeakRequest.QUEUE_SHARED
    else -> null
}

/** Mostly downwards, and at least 64 dp. */
fun isSwipeDown(dx: Float, dy: Float, density: Float) = dy >= 64 * density && dy > 2 * abs(dx)

/**
 * Takes text from "Speak" in the selection menu and from the share sheet, hands it to
 * [TtsPlaybackService] and shows the player over the app the text came from. Closing the sheet
 * leaves the reading on. As `QueueActivity` it only queues the text and shows nothing; as
 * `PlayerActivity`, which only our notification can start, it shows the player.
 */
class SpeakActivity : Activity() {
    private var service: TtsPlaybackService? = null
    private var bound = false
    private var downX = 0f
    private var downY = 0f
    private val root by lazy { modelsRoot(this).path }

    /** The speakers of the voice with this id; [render] comes with every sentence. */
    private var speakersOf = "" to emptyList<TtsSpeaker>()

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            val connected = (binder as TtsPlaybackService.LocalBinder).service
            service = connected
            connected.observer = ::render
            render(connected.controller.state)
        }

        override fun onServiceDisconnected(name: ComponentName) {
            service = null
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // After a rotation the text was already handed over.
        if (savedInstanceState == null && !accept(intent)) return finish()
        setUpSheet()
        if (activeTtsModel(root) == null) render(TtsState.NoModel)
    }

    /** The sheet is open already, so it stays, also when the text only joins the queue. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        accept(intent)
    }

    /** Watches from here, because the buttons keep the touches that start on them. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            downX = event.rawX
            downY = event.rawY
        }
        val swiped = event.actionMasked == MotionEvent.ACTION_UP &&
            isSwipeDown(event.rawX - downX, event.rawY - downY, resources.displayMetrics.density)
        if (swiped) {
            event.action = MotionEvent.ACTION_CANCEL // so that no button takes it for a tap
            finish()
        }
        return super.dispatchTouchEvent(event)
    }

    override fun onStart() {
        super.onStart()
        if (activeTtsModel(root) != null) {
            bound = bindService(Intent(this, TtsPlaybackService::class.java), connection, Context.BIND_AUTO_CREATE)
        }
    }

    override fun onStop() {
        service?.observer = null
        service = null
        if (bound) unbindService(connection)
        bound = false
        super.onStop()
    }

    /** Hands the text to the service. False when there is no sheet to show. */
    private fun accept(intent: Intent): Boolean {
        val request = speakRequest(intent.component?.className, intent.action, intent.type)
        val shared = when (request) {
            SpeakRequest.SHOW_PLAYER -> return true
            SpeakRequest.SPEAK_SELECTION -> intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)
            SpeakRequest.SPEAK_SHARED, SpeakRequest.QUEUE_SHARED -> intent.getCharSequenceExtra(Intent.EXTRA_TEXT)
            null -> null
        }
        setIntent(Intent()) // Android keeps the intent as long as the sheet; it needs no copy of the text
        // Also keeps the text small enough to send to the service.
        val text = TtsQueue.bounded(shared ?: "")
        if (prepareTtsSentences(text, ttsSettings(root).cleanMarkdown).isEmpty()) {
            toast(R.string.tts_nothing)
            return false
        }
        if (activeTtsModel(root) == null) return true
        val queue = request == SpeakRequest.QUEUE_SHARED
        val action = if (queue) TtsPlaybackService.ACTION_ENQUEUE else TtsPlaybackService.ACTION_SPEAK
        try {
            startForegroundService(TtsPlaybackService.intent(this, action, text))
        } catch (error: IllegalStateException) { // ForegroundServiceStartNotAllowedException
            Log.i("WisprFree", "tts start error=${error.javaClass.simpleName}")
            toast(R.string.tts_start_failed)
            return false
        }
        return !queue
    }

    private fun setUpSheet() {
        setContentView(R.layout.tts_player)
        val sheet = findViewById<View>(R.id.tts_sheet)
        val bottom = sheet.paddingBottom
        findViewById<View>(R.id.tts_root).apply {
            setOnClickListener { finish() }
            setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                view.setPadding(bars.left, bars.top, bars.right, 0)
                sheet.setPadding(sheet.paddingLeft, sheet.paddingTop, sheet.paddingRight, bottom + bars.bottom)
                insets
            }
        }
        onClick(R.id.tts_close) { finish() }
        onClick(R.id.tts_toggle) { service?.controller?.togglePlayPause() }
        onClick(R.id.tts_skip) { service?.controller?.skipSentence() }
        onClick(R.id.tts_next) { service?.controller?.skipNext() }
        onClick(R.id.tts_stop) {
            service?.stopReading()
            finish()
        }
        onClick(R.id.tts_speed) { at()?.let { service?.controller?.setSpeed(nextSpeed(it.speed)) } }
        onClick(R.id.tts_clean) { at()?.let { service?.controller?.setCleanMarkdown(!it.cleanMarkdown) } }
        onClick(R.id.tts_speaker) { chooseSpeaker() }
        onClick(R.id.tts_get_voice) {
            packageManager.getLaunchIntentForPackage(packageName)
                ?.putExtra(EXTRA_OPEN_TAB, OPEN_TAB_VOICES)
                ?.let(::startActivity)
            finish()
        }
        text(R.id.tts_title, getString(R.string.tts_loading))
        findViewById<View>(R.id.tts_controls).visibility = View.INVISIBLE // keeps the sheet's height
    }

    private fun render(state: TtsState) {
        val at = at(state)
        text(
            R.id.tts_title,
            when (state) {
                is TtsState.Loading -> getString(R.string.tts_loading)
                is TtsState.Speaking -> state.modelName
                is TtsState.Paused -> state.at.modelName
                is TtsState.Error -> getString(TtsPlaybackService.problemText(state.reason))
                TtsState.NoModel -> getString(R.string.tts_no_voice)
                TtsState.Idle -> getString(R.string.tts_idle)
            },
        )
        show(R.id.tts_no_voice, state == TtsState.NoModel)
        findViewById<View>(R.id.tts_controls).visibility = when {
            at != null -> View.VISIBLE
            state is TtsState.Loading -> View.INVISIBLE
            else -> View.GONE
        }
        show(R.id.tts_progress, at != null)
        show(R.id.tts_waiting, at != null && at.queueSize > 0)
        if (at == null) return

        text(R.id.tts_progress, getString(R.string.tts_progress, at.sentenceIndex + 1, at.sentenceCount))
        text(R.id.tts_waiting, getString(R.string.tts_waiting, at.queueSize))
        show(R.id.tts_next, at.queueSize > 0)
        findViewById<ImageButton>(R.id.tts_toggle).apply {
            val paused = state is TtsState.Paused
            setImageResource(if (paused) R.drawable.ic_tts_play else R.drawable.ic_tts_pause)
            contentDescription = getString(if (paused) R.string.tts_play else R.string.tts_pause)
        }
        val speed = getString(R.string.tts_speed, speedText(at.speed))
        chip(R.id.tts_speed, speed, getString(R.string.tts_speed_description, speed))
        show(R.id.tts_speaker, at.numSpeakers > 1)
        val speaker = speakerFor(speakers(at.modelId), at.speakerId, ::numbered)
        chip(R.id.tts_speaker, speaker.name, getString(R.string.tts_speaker_description, speakerText(speaker)))
        if (at.cleanMarkdown) {
            chip(R.id.tts_clean, getString(R.string.tts_clean), getString(R.string.tts_clean_description))
        } else {
            chip(R.id.tts_clean, getString(R.string.tts_raw), getString(R.string.tts_raw_description))
        }
    }

    /** A list rather than a cycle: Kokoro has 54 speakers. */
    private fun chooseSpeaker() {
        val at = at() ?: return
        PopupMenu(this, findViewById(R.id.tts_speaker)).apply {
            speakerOptions(speakers(at.modelId), at.numSpeakers, ::numbered).forEachIndexed { order, speaker ->
                menu.add(0, speaker.id, order, speakerText(speaker))
            }
            setOnMenuItemClickListener { item ->
                service?.controller?.setSpeaker(item.itemId)
                true
            }
        }.show()
    }

    private fun speakers(modelId: String): List<TtsSpeaker> {
        if (speakersOf.first != modelId) speakersOf = modelId to ttsModelSpeakers(root, modelId)
        return speakersOf.second
    }

    private fun numbered(number: Int) = getString(R.string.tts_speaker_option, number)

    private fun at(state: TtsState? = service?.controller?.state) = when (state) {
        is TtsState.Speaking -> state
        is TtsState.Paused -> state.at
        else -> null
    }

    private fun onClick(id: Int, action: () -> Unit) = findViewById<View>(id).setOnClickListener { action() }

    private fun text(id: Int, value: String) {
        findViewById<TextView>(id).text = value
    }

    private fun chip(id: Int, label: String, description: String) = findViewById<Button>(id).run {
        text = label
        contentDescription = description
    }

    private fun show(id: Int, visible: Boolean) {
        findViewById<View>(id).visibility = if (visible) View.VISIBLE else View.GONE
    }

    private fun toast(text: Int) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()

    companion object {
        /** The manifest's aliases for this activity. */
        const val QUEUE = "online.forked.wisprfree.dictation.tts.QueueActivity"
        const val PLAYER = "online.forked.wisprfree.dictation.tts.PlayerActivity"
    }
}
