package online.forked.wisprfree.dictation.capture

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.log10
import kotlin.math.sqrt

/** 120 s, the same limit as MAX_RECORDING_SECS in wispr-core. */
private const val MAX_SECONDS = 120

/** 50 ms per read, so the level meter updates 20 times a second. */
private const val READ_SAMPLES = SAMPLE_RATE / 20

/** Loudness for the meter: -50 dBFS or quieter is 0, -10 dBFS or louder is 1. */
fun meterLevel(samples: ShortArray, count: Int): Float {
    if (count == 0) return 0f
    var sum = 0.0
    for (i in 0 until count) {
        val sample = samples[i] / 32768.0
        sum += sample * sample
    }
    val db = 20 * log10(sqrt(sum / count)) // silence is -infinity, which the clamp turns into 0
    return ((db + 50) / 40).coerceIn(0.0, 1.0).toFloat()
}

/**
 * One recording, kept in memory only. Its own thread creates, reads and releases the microphone.
 * [start] and [stop] return at once, so the main thread can call them.
 */
class Recording(
    private val sessionId: Long,
    private val sourceFactory: () -> PcmSource,
    private val listener: Listener,
    private val log: (String) -> Unit = {},
    maxSeconds: Int = MAX_SECONDS,
) {
    private val maxBytes = maxSeconds.coerceIn(1, MAX_SECONDS) * SAMPLE_RATE * BYTES_PER_SAMPLE

    /**
     * Called on the recording thread. After [onCapReached] or [onFailed] the microphone is already
     * released. At most one of them is called; one already on its way can still arrive after
     * [stop], so check the session id.
     */
    interface Listener {
        fun onLevel(sessionId: Long, level: Float)
        fun onCapReached(sessionId: Long)
        fun onFailed(sessionId: Long)
    }

    private enum class End { STOPPED, CAP, FAILED }

    private val finished = CountDownLatch(1)

    // Guarded by `this`.
    private var stopping = false
    private var audio: ByteArray? = ByteArray(maxBytes)
    private var length = 0

    fun start() = Thread(::run, "wispr-recording").start()

    /** Ends the recording. Once the audio has been discarded, a later call can't bring it back. */
    @Synchronized
    fun stop(keepAudio: Boolean) {
        stopping = true
        if (!keepAudio) discard()
    }

    /**
     * Waits for the recording to end and hands over its audio, once. Returns null if it was
     * discarded, failed or took too long. Don't call it from a [Listener] callback.
     */
    fun awaitAudio(timeoutMillis: Long): ByteArray? {
        val ended = finished.await(timeoutMillis, TimeUnit.MILLISECONDS)
        synchronized(this) {
            val result = if (ended) audio?.copyOf(length) else null
            discard()
            return result
        }
    }

    private fun run() {
        val end = record()
        synchronized(this) {
            if (end == End.FAILED) discard()
            log("recording end=$end seconds=${length / (SAMPLE_RATE * BYTES_PER_SAMPLE)}")
        }
        finished.countDown()
        when (end) {
            End.STOPPED -> Unit
            End.CAP -> listener.onCapReached(sessionId)
            End.FAILED -> listener.onFailed(sessionId)
        }
    }

    private fun record(): End {
        var source: PcmSource? = null
        var started = false
        try {
            if (isStopping()) return End.STOPPED
            source = sourceFactory()
            if (isStopping()) return End.STOPPED
            source.start()
            started = true
            val samples = ShortArray(READ_SAMPLES)
            while (true) {
                val count = source.read(samples)
                append(samples, count)?.let { return it }
                listener.onLevel(sessionId, meterLevel(samples, count))
            }
        } catch (error: Exception) {
            log("recording error=${error.javaClass.simpleName}")
            // After a stop, what was recorded so far is still good.
            return if (isStopping()) End.STOPPED else End.FAILED
        } finally {
            if (started) closing("stop") { source?.stop() }
            closing("release") { source?.release() }
        }
    }

    /** Adds the samples as little-endian bytes. Returns a reason to end, or null to go on. */
    @Synchronized
    private fun append(samples: ShortArray, count: Int): End? {
        val target = audio
        if (stopping || target == null) return End.STOPPED
        for (i in 0 until minOf(count, (maxBytes - length) / BYTES_PER_SAMPLE)) {
            val sample = samples[i].toInt()
            target[length++] = sample.toByte()
            target[length++] = (sample shr 8).toByte()
        }
        return if (length == maxBytes) End.CAP else null
    }

    @Synchronized
    private fun isStopping() = stopping

    @Synchronized
    private fun discard() {
        stopping = true
        audio?.fill(0)
        audio = null
        length = 0
    }

    /** The audio is already safe here, so a failure to close the microphone is only logged. */
    private fun closing(step: String, action: () -> Unit) {
        try {
            action()
        } catch (error: Exception) {
            log("recording $step error=${error.javaClass.simpleName}")
        }
    }
}
