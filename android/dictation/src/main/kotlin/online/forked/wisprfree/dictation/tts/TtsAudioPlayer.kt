package online.forked.wisprfree.dictation.tts

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Handler
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** The part of `AudioTrack` that [TtsAudioPlayer] needs. */
interface PcmTrack {
    /** Takes what fits without waiting. Returns the bytes taken, or a negative error. */
    fun write(pcm16: ByteArray, offset: Int, size: Int): Int

    /** Frames heard so far. Counts on and wraps like an `Int`. */
    val playedFrames: Int
    fun play()
    fun pause()

    /** Drops what was written but not heard. */
    fun flush()
    fun setVolume(volume: Float)
    fun release()
}

/**
 * Writes one sentence at a time from its own thread. Every step holds [lock] and never blocks in
 * the track, so [stop] and [pause] act at once and no stale audio is written after them.
 */
class TtsAudioPlayer(
    private val open: (sampleRate: Int) -> PcmTrack,
    private val callbacks: Executor,
    private val log: (String) -> Unit = {},
) : SpeechPlayer {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "wispr-tts-audio") }
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()

    // All guarded by [lock].
    private var track: PcmTrack? = null
    private var trackRate = 0
    private var writtenFrames = 0
    private var request = 0L
    private var paused = false
    private var volume = 1f

    override fun play(pcm16: ByteArray, sampleRate: Int, done: (Boolean) -> Unit) {
        val mine = lock.withLock { ++request }
        try {
            worker.execute {
                val heard = try {
                    lock.withLock { stream(mine, pcm16, sampleRate) }
                } catch (_: Exception) {
                    false // reported through `done`: the output can't be opened or used
                } finally {
                    pcm16.fill(0)
                }
                if (heard != null) callbacks.execute { done(heard) }
            }
        } catch (_: RejectedExecutionException) {
            pcm16.fill(0) // shut down: nobody is listening any more
        }
    }

    override fun pause() = lock.withLock {
        paused = true
        track?.pause()
        changed.signalAll()
    }

    override fun resume() = lock.withLock {
        paused = false
        track?.play()
        changed.signalAll()
    }

    override fun stop() = lock.withLock {
        request++
        paused = false
        closeTrack()
        changed.signalAll()
    }

    override fun duck(on: Boolean) = lock.withLock {
        volume = if (on) DUCKED_VOLUME else 1f
        track?.setVolume(volume) ?: Unit
    }

    override fun shutdown() {
        stop()
        worker.shutdown()
    }

    /** True once heard, false when the output failed, null when cut by [stop]. */
    private fun stream(mine: Long, speech: ByteArray, sampleRate: Int): Boolean? {
        if (mine != request) return null
        val output = trackFor(sampleRate)
        val lastFrame = writtenFrames + speech.size / BYTES_PER_FRAME
        // The silence pushes the last of the speech out: Android can hold back a small rest.
        for (part in listOf(speech, ByteArray(sampleRate / TAIL_PER_SECOND * BYTES_PER_FRAME))) {
            var offset = 0
            var idle = 0
            while (offset < part.size) {
                if (!myTurn(mine)) return null
                val size = minOf(part.size - offset, sampleRate / CHUNKS_PER_SECOND * BYTES_PER_FRAME)
                val taken = output.write(part, offset, size)
                if (taken < 0) return failed()
                offset += taken
                writtenFrames += taken / BYTES_PER_FRAME
                idle = if (taken > 0) 0 else idle + 1
                if (idle > MAX_IDLE_POLLS) return failed()
                if (taken == 0) poll()
            }
        }
        var idle = 0
        var before = output.playedFrames
        while (true) {
            if (!myTurn(mine)) return null
            val played = output.playedFrames
            if (lastFrame - played <= 0) return true
            idle = if (played != before) 0 else idle + 1
            if (idle > MAX_IDLE_POLLS) return failed()
            before = played
            poll()
        }
    }

    /** Waits while paused. False when [stop] or a newer sentence came. */
    private fun myTurn(mine: Long): Boolean {
        while (paused && mine == request) changed.await()
        return mine == request
    }

    /** Lets the other threads in while the track plays. */
    private fun poll() {
        changed.await(POLL_MILLIS, TimeUnit.MILLISECONDS)
    }

    private fun failed(): Boolean {
        closeTrack()
        return false
    }

    private fun trackFor(sampleRate: Int): PcmTrack {
        track?.let { if (trackRate == sampleRate) return it }
        closeTrack()
        return open(sampleRate).also {
            track = it
            trackRate = sampleRate
            it.setVolume(volume)
            if (!paused) it.play()
        }
    }

    private fun closeTrack() {
        val old = track
        track = null
        writtenFrames = 0
        // Without pause and flush, what is in the buffer could still be heard.
        if (old != null) cleanUp(log, old::pause, old::flush, old::release)
    }

    private companion object {
        const val BYTES_PER_FRAME = 2
        const val CHUNKS_PER_SECOND = 10
        const val TAIL_PER_SECOND = 8
        const val POLL_MILLIS = 20L
        const val MAX_IDLE_POLLS = 250 // about 5 s
        const val DUCKED_VOLUME = 0.2f
    }
}

private val SPEECH: AudioAttributes = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_MEDIA)
    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
    .build()

class AndroidPcmTrack(sampleRate: Int) : PcmTrack {
    private val track: AudioTrack

    init {
        val halfSecond = sampleRate // two bytes per frame
        val smallest = AudioTrack.getMinBufferSize(sampleRate, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        track = AudioTrack.Builder()
            .setAudioAttributes(SPEECH)
            .setAudioFormat(
                AudioFormat.Builder()
                    .setSampleRate(sampleRate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .build(),
            )
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(maxOf(smallest, halfSecond))
            .build()
        // Start with the first piece instead of a full buffer, which a short sentence never fills.
        try {
            track.setStartThresholdInFrames(minOf(sampleRate / 20, track.bufferSizeInFrames))
        } catch (error: IllegalStateException) {
            track.release()
            throw error
        }
    }

    override fun write(pcm16: ByteArray, offset: Int, size: Int) =
        track.write(pcm16, offset, size, AudioTrack.WRITE_NON_BLOCKING)

    override val playedFrames get() = track.playbackHeadPosition
    override fun play() = track.play()

    override fun pause() = track.pause()
    override fun flush() = track.flush()

    override fun setVolume(volume: Float) {
        track.setVolume(volume)
    }

    override fun release() = track.release()
}

class AndroidAudioFocus(context: Context, handler: Handler, onChange: (Int) -> Unit) : AudioFocus {
    private val manager = context.getSystemService(AudioManager::class.java)
    private val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(SPEECH)
        .setOnAudioFocusChangeListener(onChange, handler)
        .build()

    override fun request() = manager.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED

    override fun abandon() {
        manager.abandonAudioFocusRequest(request)
    }
}
