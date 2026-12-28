package online.forked.wisprfree.dictation.tts

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.RemoteException
import android.util.Log

private const val MSG_PLAY = 1
private const val MSG_STOP = 2
private const val MSG_REPORT = 3
private const val KEY_NUMBER = "number"
private const val KEY_MODEL = "model"
private const val KEY_SPEAKER = "speaker"
private const val KEY_SPEED = "speed"

/** As long as [TtsEngineHolder] keeps the voice, so that the next speaker needs no loading. */
private const val KEEP_BOUND_MILLIS = 10_000L

/** The service's end: turns messages into calls of [preview] and sends its reports back. */
internal fun ttsPreviewMessenger(preview: () -> TtsPreview) = Messenger(
    Handler(Looper.getMainLooper()) { message ->
        when (message.what) {
            MSG_PLAY -> {
                val answer = message.replyTo
                val number = message.data.getLong(KEY_NUMBER)
                val model = message.data.getString(KEY_MODEL)
                if (answer != null && model != null) {
                    preview().play(model, message.data.getInt(KEY_SPEAKER), message.data.getFloat(KEY_SPEED)) {
                        answer.report(number, it)
                    }
                }
            }
            MSG_STOP -> preview().stop()
        }
        true
    },
)

private fun Messenger.report(number: Long, report: TtsPreviewReport) = try {
    send(Message.obtain(null, MSG_REPORT, report.ordinal, 0).apply { data = Bundle().apply { putLong(KEY_NUMBER, number) } })
} catch (error: RemoteException) {
    // The app is gone; unbinding stops the preview.
    Log.i("WisprFree", "tts preview report error=${error.javaClass.simpleName}")
    Unit
}

/**
 * The app's end. Only binds, never starts: a bound service needs no notification and goes with the
 * app. A voice that crashes the `:tts` process is reported as a failed preview. Main thread only.
 */
class ServiceTtsPreviewLink(private val context: Context) : TtsPreviewLink {
    private val main = Handler(Looper.getMainLooper())
    private val unbindLater = Runnable(::unbind)
    private var connection: Connection? = null
    private var number = 0L
    private var report: ((TtsPreviewReport) -> Unit)? = null

    private val answers = Messenger(
        Handler(Looper.getMainLooper()) { message ->
            val report = TtsPreviewReport.entries.getOrNull(message.arg1)
            if (message.what == MSG_REPORT && report != null && message.data.getLong(KEY_NUMBER) == number) tell(report)
            true
        },
    )

    override fun play(number: Long, model: String, speaker: Int, speed: Float, report: (TtsPreviewReport) -> Unit) {
        main.removeCallbacks(unbindLater)
        this.number = number
        this.report = report
        val request = Message.obtain(null, MSG_PLAY).apply {
            replyTo = answers
            data = Bundle().apply {
                putLong(KEY_NUMBER, number)
                putString(KEY_MODEL, model)
                putInt(KEY_SPEAKER, speaker)
                putFloat(KEY_SPEED, speed)
            }
        }
        val open = connection
        if (open != null) return open.send(request)
        val new = Connection(request)
        connection = new
        val intent = Intent(context, TtsPlaybackService::class.java).setAction(TtsPlaybackService.ACTION_PREVIEW)
        if (!context.bindService(intent, new, Context.BIND_AUTO_CREATE)) new.lost("bind refused")
    }

    override fun stop() {
        report = null
        connection?.send(Message.obtain(null, MSG_STOP))
    }

    override fun rest() {
        main.removeCallbacks(unbindLater)
        main.postDelayed(unbindLater, KEEP_BOUND_MILLIS)
    }

    /** The service stops the preview when nobody is bound for one. */
    override fun close() {
        report = null
        unbind()
    }

    private fun unbind() {
        main.removeCallbacks(unbindLater)
        val old = connection ?: return
        connection = null
        context.unbindService(old)
    }

    private fun tell(how: TtsPreviewReport) {
        val tell = report
        if (how != TtsPreviewReport.PLAYING) report = null
        tell?.invoke(how)
    }

    /** [waiting] is sent once the service is there; a later command replaces it. */
    private inner class Connection(private var waiting: Message?) : ServiceConnection {
        private var service: Messenger? = null

        fun send(message: Message) {
            val target = service
            if (target == null) {
                waiting = message
                return
            }
            try {
                target.send(message)
            } catch (error: RemoteException) {
                lost(error.javaClass.simpleName)
            }
        }

        fun lost(why: String) {
            if (connection !== this) return
            Log.i("WisprFree", "tts preview lost=$why")
            unbind() // else Android would start the service again by itself
            tell(TtsPreviewReport.FAILED)
        }

        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            if (connection !== this) return
            service = Messenger(binder)
            val first = waiting
            waiting = null
            first?.let(::send)
        }

        override fun onServiceDisconnected(name: ComponentName) = lost("process died")
        override fun onBindingDied(name: ComponentName) = lost("binding died")
        override fun onNullBinding(name: ComponentName) = lost("no binder")
    }
}
