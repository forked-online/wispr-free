package online.forked.wisprfree.dictation.tts

/** What the user gets to know about a text they sent. */
sealed interface TtsNotice {
    data object NothingToSpeak : TtsNotice
    data object QueueFull : TtsNotice
    data object NoVoice : TtsNotice
    data object ReadingNow : TtsNotice
    data class Queued(val waiting: Int) : TtsNotice
    data object StartFailed : TtsNotice
}

/** Hands texts to [TtsController], but only while Android lets the service run in the foreground. */
class TtsRequests(private val controller: TtsController, private val host: Host) {
    interface Host {
        /** False when Android refuses. Without it, reading would be cut off in the background. */
        fun promoteToForeground(): Boolean
        fun tell(notice: TtsNotice)

        /** Nothing is being read: leave the foreground and end the service. */
        fun finish()
    }

    fun speak(text: String) = request {
        if (controller.speakNow(text)) null else TtsNotice.NothingToSpeak
    }

    fun enqueue(text: String) = request {
        when (val result = controller.enqueue(text)) {
            EnqueueResult.Empty -> TtsNotice.NothingToSpeak
            EnqueueResult.QueueFull -> TtsNotice.QueueFull
            is EnqueueResult.Enqueued -> when {
                controller.state == TtsState.NoModel -> TtsNotice.NoVoice
                result.size == 0 -> TtsNotice.ReadingNow
                else -> TtsNotice.Queued(result.size)
            }
        }
    }

    private fun request(action: () -> TtsNotice?) {
        val notice = if (host.promoteToForeground()) {
            action()
        } else {
            controller.startRefused()
            TtsNotice.StartFailed
        }
        notice?.let(host::tell)
        if (!controller.state.isActive) host.finish()
    }
}
