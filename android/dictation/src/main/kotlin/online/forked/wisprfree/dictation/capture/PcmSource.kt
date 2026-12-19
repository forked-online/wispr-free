package online.forked.wisprfree.dictation.capture

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder

internal const val SAMPLE_RATE = 16_000
internal const val BYTES_PER_SAMPLE = 2

/** A blocking microphone. One thread makes every call, including creating it. Any call may throw. */
interface PcmSource {
    fun start()

    /** Blocks until samples arrive and returns how many. */
    fun read(into: ShortArray): Int
    fun stop()
    fun release()
}

// Without the permission AudioRecord stays uninitialized, which the init block reports.
@SuppressLint("MissingPermission")
class AndroidPcmSource : PcmSource {
    private val recorder: AudioRecord

    init {
        // An unsupported format gives a negative size; the constructor or the check below reports it.
        val minimum = AudioRecord.getMinBufferSize(
            SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT,
        )
        recorder = AudioRecord(
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
            maxOf(minimum, SAMPLE_RATE * BYTES_PER_SAMPLE),
        )
        if (recorder.state != AudioRecord.STATE_INITIALIZED) {
            recorder.release() // nobody else gets a reference to release
            error("AudioRecord is not initialized")
        }
    }

    override fun start() {
        recorder.startRecording()
        check(recorder.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "AudioRecord did not start" }
    }

    override fun read(into: ShortArray): Int {
        val count = recorder.read(into, 0, into.size)
        // A blocking read returns 0 only when the recorder has stopped.
        check(count > 0) { "AudioRecord read returned $count" }
        return count
    }

    override fun stop() = recorder.stop()
    override fun release() = recorder.release()
}
