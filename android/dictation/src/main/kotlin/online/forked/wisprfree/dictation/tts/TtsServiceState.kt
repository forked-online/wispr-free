package online.forked.wisprfree.dictation.tts

/** Brings the service in line with what is being read. A step that throws never holds up the others. */
class TtsServiceState(private val device: Device, private val log: (String) -> Unit) {
    interface Device {
        fun registerNoiseReceiver()
        fun unregisterNoiseReceiver()
        fun acquireWakeLock()
        fun releaseWakeLock()
        fun updateSession(state: TtsState)
        fun updateNotification(state: TtsState)
        fun updateSheet(state: TtsState)
        fun leaveForeground()
        fun stopService()
    }

    /** Set once Android lets the service run in the foreground. */
    var foreground = false
    private var listeningForNoise = false

    fun show(state: TtsState) {
        val reading = state is TtsState.Loading || state is TtsState.Speaking
        cleanUp(
            log,
            { listenForNoise(state.needsNoiseWarning) },
            // Renewed with every sentence, so the limit only matters if something hangs.
            { if (reading) device.acquireWakeLock() else device.releaseWakeLock() },
            { device.updateSession(state) },
            { if (foreground) device.updateNotification(state) },
            { device.updateSheet(state) },
        )
    }

    fun finish() {
        val leave = foreground
        foreground = false
        cleanUp(log, { if (leave) device.leaveForeground() }, device::stopService)
    }

    /** For the end of the service, which a throwing receiver must not hold up either. */
    fun shutdown() = cleanUp(log, { listenForNoise(false) }, device::releaseWakeLock)

    private fun listenForNoise(on: Boolean) {
        if (on == listeningForNoise) return
        listeningForNoise = false // stays so when registering fails, so the next state tries again
        if (on) device.registerNoiseReceiver() else device.unregisterNoiseReceiver()
        listeningForNoise = on
    }
}
