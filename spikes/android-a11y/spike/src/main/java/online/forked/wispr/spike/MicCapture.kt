package online.forked.wispr.spike

import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.util.Log
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.sqrt

internal object MicCapture {
    private val activeRecorder = AtomicReference<AudioRecord?>()
    private val recorderLock = Any()

    fun cancel() {
        synchronized(recorderLock) {
            activeRecorder.get()?.let { active ->
                try {
                    if (active.recordingState == AudioRecord.RECORDSTATE_RECORDING) active.stop()
                } catch (error: IllegalStateException) {
                    Log.w("WisprSpike", "mic=cancel_error exception=${error.javaClass.simpleName}")
                }
            }
        }
    }

    fun capture() {
        var recorder: AudioRecord? = null
        try {
            val minimum = AudioRecord.getMinBufferSize(16_000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
            require(minimum > 0) { "invalid_buffer_size=$minimum" }
            val active = AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, 16_000, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT, maxOf(minimum, 16_000))
            recorder = active
            synchronized(recorderLock) {
                check(activeRecorder.compareAndSet(null, active)) { "capture_already_active" }
                active.startRecording()
            }
            val samples = ShortArray(1_600)
            var totalSquares = 0.0
            var totalPeak = 0
            var totalCount = 0L
            repeat(5) { second ->
                var squares = 0.0
                var peak = 0
                var count = 0L
                val until = System.nanoTime() + 1_000_000_000L
                while (System.nanoTime() < until) {
                    val read = active.read(samples, 0, samples.size, AudioRecord.READ_BLOCKING)
                    check(read >= 0) { "read_error=$read" }
                    for (index in 0 until read) {
                        val value = samples[index].toInt()
                        val square = value.toDouble() * value
                        squares += square
                        totalSquares += square
                        peak = maxOf(peak, kotlin.math.abs(value))
                        totalPeak = maxOf(totalPeak, kotlin.math.abs(value))
                    }
                    count += read
                    totalCount += read
                }
                val rms = if (count == 0L) 0.0 else sqrt(squares / count)
                val silenced = active.activeRecordingConfiguration?.isClientSilenced?.toString() ?: "unknown"
                Log.i("WisprSpike", "mic=second second=${second + 1} rms=$rms peak=$peak isClientSilenced=$silenced")
            }
            val totalRms = if (totalCount == 0L) 0.0 else sqrt(totalSquares / totalCount)
            val silenced = active.activeRecordingConfiguration?.isClientSilenced?.toString() ?: "unknown"
            Log.i("WisprSpike", "mic=total seconds=5 rms=$totalRms peak=$totalPeak isClientSilenced=$silenced")
        } catch (error: Exception) {
            Log.e("WisprSpike", "mic=error exception=${error.javaClass.simpleName} message=${error.message}")
        } finally {
            recorder?.let { active ->
                synchronized(recorderLock) {
                    try {
                        if (active.recordingState == AudioRecord.RECORDSTATE_RECORDING) active.stop()
                    } catch (error: IllegalStateException) {
                        Log.w("WisprSpike", "mic=stop_error exception=${error.javaClass.simpleName}")
                    }
                    active.release()
                    activeRecorder.compareAndSet(active, null)
                }
            }
        }
    }
}
