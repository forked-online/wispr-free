package online.forked.wisprfree.dictation.tts

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Binder
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import android.widget.Toast
import online.forked.wisprfree.core.TtsSettingsPatch
import online.forked.wisprfree.core.activeTtsModel
import online.forked.wisprfree.core.installedTtsModels
import online.forked.wisprfree.core.prepareTtsSentences
import online.forked.wisprfree.core.ttsSettings
import online.forked.wisprfree.core.updateTtsSettings
import online.forked.wisprfree.dictation.R
import online.forked.wisprfree.dictation.engine.modelsRoot

/**
 * Reads aloud in the background and connects Android to [TtsController]: notification, lock screen,
 * earbud buttons and the player sheet. The app binds to it for voice previews, which never start it or
 * put it in the foreground. Log states and timings, never what is read.
 */
class TtsPlaybackService : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private val binder = LocalBinder()
    private lateinit var session: MediaSession
    private lateinit var wakeLock: PowerManager.WakeLock
    private var lastStartId = 0

    /** The sheet binds from the same process, so it uses these directly. */
    inner class LocalBinder : Binder() {
        val service get() = this@TtsPlaybackService
    }

    lateinit var controller: TtsController
        private set
    private lateinit var requests: TtsRequests
    private lateinit var preview: TtsPreview
    private val previews = ttsPreviewMessenger { preview }
    private val serviceState = TtsServiceState(Device(), ::log)

    /** The open sheet, if any. Called on the main thread. */
    var observer: ((TtsState) -> Unit)? = null

    private val becomingNoisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) controller.onBecomingNoisy()
        }
    }

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.tts_channel), NotificationManager.IMPORTANCE_LOW),
        )
        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "WisprFree:tts")
            .apply { setReferenceCounted(false) }
        session = MediaSession(this, "WisprFree").apply { setCallback(MediaButtons(), handler) }
        val post = { task: Runnable -> handler.post(task); Unit }
        val engine = TtsEngineHolder(ttsSource(this), post, ::onVoiceReleased, ::log)
        controller = TtsController(
            engine,
            TtsAudioPlayer(::AndroidPcmTrack, post, ::log),
            AndroidAudioFocus(this, handler) { controller.onAudioFocusChange(it) },
            AndroidTtsPlatform(),
        )
        requests = TtsRequests(controller, Host())
        preview = TtsPreview(
            engine,
            TtsAudioPlayer(::AndroidPcmTrack, post, ::log),
            // Every loss of focus is a negative number; so short a sample need not come back after it.
            AndroidAudioFocus(this, handler) { if (it < 0) preview.stop() },
            object : TtsPreview.Reading {
                override val isReading get() = controller.state.isReading
                override fun pause() = controller.pause()
            },
            { prepareTtsSentences(PREVIEW_TEXT, true).joinToString(" ") },
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStartId = startId
        val text = intent?.getStringExtra(EXTRA_TEXT).orEmpty()
        when (intent?.action) {
            ACTION_SPEAK -> requests.speak(text)
            ACTION_ENQUEUE -> requests.enqueue(text)
            else -> {
                when (intent?.action) {
                    ACTION_TOGGLE_PAUSE -> controller.togglePlayPause()
                    ACTION_NEXT -> controller.next()
                    ACTION_STOP -> controller.stop()
                }
                // `requests` does this itself.
                if (!controller.state.isActive) serviceState.finish()
            }
        }
        return START_NOT_STICKY // a restart would have no text to read
    }

    override fun onBind(intent: Intent?): IBinder =
        if (intent?.action == ACTION_PREVIEW) previews.binder else binder

    /** The app left or died. True, so that Android also tells of the unbinding after the next bind. */
    override fun onUnbind(intent: Intent?): Boolean {
        if (intent?.action != ACTION_PREVIEW) return super.onUnbind(intent)
        preview.stop()
        return true
    }

    @Suppress("DEPRECATION") // Android 14+ no longer sends the RUNNING levels; 13 does.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // Not UI_HIDDEN: that comes whenever the sheet closes.
        if (level == TRIM_MEMORY_RUNNING_LOW || level == TRIM_MEMORY_RUNNING_CRITICAL || level >= TRIM_MEMORY_BACKGROUND) {
            controller.trimMemory()
        }
    }

    override fun onDestroy() {
        cleanUp(
            ::log,
            { preview.shutdown() },
            { controller.shutdown() },
            serviceState::shutdown,
            { session.release() },
            { handler.removeCallbacksAndMessages(null) },
        )
        log("tts service stopped")
        super.onDestroy()
    }

    /** For the sheet's Stop button. */
    fun stopReading() {
        controller.stop()
        serviceState.finish()
    }

    /** Ten seconds after the last sentence. A paused text keeps its notification. */
    private fun onVoiceReleased() {
        if (!controller.state.isActive) serviceState.finish()
    }

    private fun onState(state: TtsState) {
        log("tts state=${state.javaClass.simpleName}")
        if (state.isReading) preview.stop()
        serviceState.show(state)
    }

    private fun showInSession(state: TtsState) {
        val playback = when (state) {
            is TtsState.Loading -> PlaybackState.STATE_BUFFERING
            is TtsState.Speaking -> PlaybackState.STATE_PLAYING
            is TtsState.Paused -> PlaybackState.STATE_PAUSED
            is TtsState.Error -> PlaybackState.STATE_ERROR
            TtsState.Idle, TtsState.NoModel -> PlaybackState.STATE_STOPPED
        }
        val builder = PlaybackState.Builder().setState(playback, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f)
        if (state.isActive) {
            builder.setActions(
                PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                    PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_STOP,
            )
            // Android 13+ builds the lock-screen buttons from here and has none for ACTION_STOP.
            builder.addCustomAction(ACTION_STOP, getString(R.string.tts_stop), R.drawable.ic_tts_stop)
        }
        session.setPlaybackState(builder.build())
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title(state))
                .putString(MediaMetadata.METADATA_KEY_ARTIST, details(state))
                .build(),
        )
        session.isActive = state.isActive
    }

    /** Holds the voice's name and the progress, never the text: it shows on the lock screen. */
    private fun notification(state: TtsState): Notification {
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_tts_voice)
            .setContentTitle(title(state))
            .setContentText(details(state))
            .setContentIntent(
                PendingIntent.getActivity(
                    this, 0,
                    Intent().setClassName(this, SpeakActivity.PLAYER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    PendingIntent.FLAG_IMMUTABLE,
                ),
            )
            .setDeleteIntent(service(ACTION_STOP))
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setOngoing(state.isActive && state !is TtsState.Paused)
        val style = Notification.MediaStyle().setMediaSession(session.sessionToken)
        if (state.isActive) {
            if (state is TtsState.Paused) {
                builder.addAction(action(R.drawable.ic_tts_play, R.string.tts_play, ACTION_TOGGLE_PAUSE))
            } else {
                builder.addAction(action(R.drawable.ic_tts_pause, R.string.tts_pause, ACTION_TOGGLE_PAUSE))
            }
            builder.addAction(action(R.drawable.ic_tts_next, R.string.tts_next_short, ACTION_NEXT))
            builder.addAction(action(R.drawable.ic_tts_stop, R.string.tts_stop, ACTION_STOP))
            style.setShowActionsInCompactView(0, 1, 2)
        }
        return builder.setStyle(style).build()
    }

    private fun action(icon: Int, label: Int, action: String) =
        Notification.Action.Builder(Icon.createWithResource(this, icon), getString(label), service(action)).build()

    private fun service(action: String): PendingIntent =
        PendingIntent.getService(this, 0, intent(this, action), PendingIntent.FLAG_IMMUTABLE)

    private fun title(state: TtsState) = getString(
        when (state) {
            is TtsState.Loading -> R.string.tts_loading
            is TtsState.Speaking -> R.string.tts_reading
            is TtsState.Paused -> R.string.tts_paused
            is TtsState.Error -> problemText(state.reason)
            TtsState.NoModel -> R.string.tts_no_voice
            TtsState.Idle -> R.string.tts_idle
        },
    )

    private fun details(state: TtsState): String? {
        val at = when (state) {
            is TtsState.Loading -> return state.modelName
            is TtsState.Speaking -> state
            is TtsState.Paused -> state.at
            else -> return null
        }
        val progress = getString(R.string.tts_progress, at.sentenceIndex + 1, at.sentenceCount)
        val waiting = if (at.queueSize > 0) " · " + getString(R.string.tts_waiting, at.queueSize) else ""
        return "${at.modelName} · $progress$waiting"
    }

    private fun log(line: String) {
        Log.i("WisprFree", line)
    }

    /** Earbuds, watches and the lock screen. */
    private inner class MediaButtons : MediaSession.Callback() {
        override fun onPlay() = controller.resume()
        override fun onPause() = controller.pause()
        override fun onSkipToNext() = controller.next()
        override fun onStop() = stopReading()
        override fun onCustomAction(action: String, extras: Bundle?) {
            if (action == ACTION_STOP) stopReading()
        }
    }

    private inner class Host : TtsRequests.Host {
        /** Must follow every `startForegroundService`, even when there turns out to be nothing to read. */
        override fun promoteToForeground(): Boolean = try {
            startForeground(NOTIFICATION, notification(controller.state), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            serviceState.foreground = true
            true
        } catch (error: RuntimeException) {
            // ForegroundServiceStartNotAllowedException, SecurityException: Android's own refusals.
            log("tts foreground error=${error.javaClass.simpleName}")
            false
        }

        override fun tell(notice: TtsNotice) {
            val text = when (notice) {
                TtsNotice.NothingToSpeak -> getString(R.string.tts_nothing)
                TtsNotice.QueueFull -> getString(R.string.tts_queue_full)
                TtsNotice.NoVoice -> getString(R.string.tts_no_voice)
                TtsNotice.ReadingNow -> getString(R.string.tts_reading_now)
                is TtsNotice.Queued -> getString(R.string.tts_queued, notice.waiting)
                TtsNotice.StartFailed -> getString(R.string.tts_start_failed)
            }
            Toast.makeText(this@TtsPlaybackService, text, Toast.LENGTH_SHORT).show()
        }

        override fun finish() = serviceState.finish()
    }

    private inner class Device : TtsServiceState.Device {
        override fun registerNoiseReceiver() {
            val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
            registerReceiver(becomingNoisy, filter, RECEIVER_NOT_EXPORTED)
        }
        override fun unregisterNoiseReceiver() = unregisterReceiver(becomingNoisy)
        override fun acquireWakeLock() = wakeLock.acquire(WAKE_LIMIT_MILLIS)
        override fun releaseWakeLock() = wakeLock.release()
        override fun updateSession(state: TtsState) = showInSession(state)
        override fun updateNotification(state: TtsState) =
            getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification(state))
        override fun updateSheet(state: TtsState) {
            observer?.invoke(state)
        }
        override fun leaveForeground() = stopForeground(STOP_FOREGROUND_REMOVE)

        /** Lives on while the sheet is bound. A start that is already on its way keeps it running. */
        override fun stopService() {
            stopSelf(lastStartId)
        }
    }

    private inner class AndroidTtsPlatform : TtsPlatform {
        private val root = modelsRoot(this@TtsPlaybackService).path

        override fun prepare(text: String, cleanMarkdown: Boolean) = prepareTtsSentences(text, cleanMarkdown)
        override fun activeVoice(): Voice? {
            val id = activeTtsModel(root) ?: return null
            return Voice(id, installedTtsModels(root).firstOrNull { it.id == id }?.name ?: id)
        }
        override fun loadSettings() = ttsSettings(root)
        override fun updateSettings(patch: TtsSettingsPatch) {
            updateTtsSettings(root, patch)
        }
        override fun render(state: TtsState) = onState(state)
        override fun log(line: String) = this@TtsPlaybackService.log(line)
    }

    companion object {
        const val ACTION_SPEAK = "online.forked.wisprfree.tts.SPEAK"
        const val ACTION_ENQUEUE = "online.forked.wisprfree.tts.ENQUEUE"
        const val ACTION_TOGGLE_PAUSE = "online.forked.wisprfree.tts.TOGGLE_PAUSE"
        const val ACTION_NEXT = "online.forked.wisprfree.tts.NEXT"
        const val ACTION_STOP = "online.forked.wisprfree.tts.STOP"

        /** For binding only; `onStartCommand` does nothing with it. */
        const val ACTION_PREVIEW = "online.forked.wisprfree.tts.PREVIEW"
        private const val EXTRA_TEXT = "text"
        private const val CHANNEL = "tts"
        private const val NOTIFICATION = 1
        private const val WAKE_LIMIT_MILLIS = 10 * 60_000L

        fun intent(context: Context, action: String, text: String? = null): Intent =
            Intent(context, TtsPlaybackService::class.java).setAction(action).putExtra(EXTRA_TEXT, text)

        fun problemText(problem: TtsProblem) = when (problem) {
            TtsProblem.VOICE_FAILED -> R.string.tts_voice_failed
            TtsProblem.AUDIO_FAILED -> R.string.tts_audio_failed
            TtsProblem.START_FAILED -> R.string.tts_start_failed
        }
    }
}
