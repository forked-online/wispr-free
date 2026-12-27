package online.forked.wisprfree.dictation.compare

import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import online.forked.wisprfree.dictation.tts.SpeechSynthesizer

/** What every voice says when voices are compared (#138): about 15 s, in words any lexicon has. */
const val TTS_SAMPLE_TEXT =
    "All the tests passed, and the new build is ready for your phone. " +
        "I fixed the crash on the settings screen and added a test for it. " +
        "Next, install the build, open a long reply, and listen while you walk. " +
        "If it sounds right, I will merge the change."

/** The longest sample kept. More than three minutes at 44.1 kHz, so only an odd voice reaches it. */
const val MAX_SAMPLE_BYTES = 16 * 1024 * 1024

/** What all samples of one run may take together, in the process that shows the app. */
const val MAX_TOTAL_SAMPLE_BYTES = 32 * 1024 * 1024

/** Load and speak; a voice that takes longer counts as failed. */
private const val VOICE_TIMEOUT_MILLIS = 180_000L

/** What one voice did with [TTS_SAMPLE_TEXT]. */
sealed interface TtsCompareOutcome {
    /** Holds the sample in memory until [close] wipes it. It is never written to disk. */
    class Measured(
        val loadMs: Long,
        /** From the start of synthesis to the first audio. */
        val ttfaMs: Long,
        val synthMs: Long,
        /** Length of the whole speech, also when [pcm16] was cut at [MAX_SAMPLE_BYTES]. */
        val audioMs: Long,
        val peakBytes: Long?,
        val sampleRate: Int,
        /** Empty when there was no room for it. */
        val pcm16: ByteArray,
    ) : TtsCompareOutcome, AutoCloseable {
        fun withoutSample() = Measured(loadMs, ttfaMs, synthMs, audioMs, peakBytes, sampleRate, ByteArray(0))
        override fun close() = pcm16.fill(0)
        override fun toString() =
            "Measured(loadMs=$loadMs, ttfaMs=$ttfaMs, synthMs=$synthMs, audioMs=$audioMs, peakBytes=$peakBytes)"
    }

    /** The helper process crashed, timed out or reported an error. */
    data object Failed : TtsCompareOutcome

    /** Cancelled before this voice was done. */
    data object Skipped : TtsCompareOutcome
}

data class TtsCompareRow(val modelId: String, val outcome: TtsCompareOutcome)

/** Speaks the sample with one voice in a process of its own. */
interface TtsHelper {
    /**
     * Calls [answer] from any thread, without the sample when it takes more than [roomBytes]. Closing the result ends the process and waits until it is gone.
     */
    fun start(modelId: String, roomBytes: Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable
}

/** The first answer counts. A sample that comes too late is wiped, since nobody would do it. */
private class TtsAnswer {
    private val result = CompletableFuture<TtsCompareOutcome>()

    fun give(outcome: TtsCompareOutcome) {
        if (!result.complete(outcome)) (outcome as? TtsCompareOutcome.Measured)?.close()
    }

    fun await(timeoutMillis: Long): TtsCompareOutcome = try {
        result.get(timeoutMillis, TimeUnit.MILLISECONDS)
    } catch (_: TimeoutException) {
        give(TtsCompareOutcome.Failed)
        result.get() // the sample, if it came at the last moment
    }
}

/**
 * Speaks the same text with each voice, one at a time, in the given order. A voice that crashes or
 * hangs fails only its own row. A voice listed twice speaks once. [run] blocks; the caller owns the samples in the rows it returns.
 */
class TtsCompareRun(
    private val helper: TtsHelper,
    private val log: (String) -> Unit = {},
    private val timeoutMillis: Long = VOICE_TIMEOUT_MILLIS,
    private val maxTotalBytes: Int = MAX_TOTAL_SAMPLE_BYTES,
) {
    private val cancelled = AtomicBoolean(false)
    private val current = AtomicReference<TtsAnswer?>(null)

    /** Ends the voice in progress and skips the rest. */
    fun cancel() {
        cancelled.set(true)
        current.get()?.give(TtsCompareOutcome.Skipped)
    }

    fun run(models: List<String>): List<TtsCompareRow> {
        var room = maxTotalBytes
        return models.distinct().map { id ->
            var outcome = speak(id, room)
            if (outcome is TtsCompareOutcome.Measured) {
                if (outcome.pcm16.size > room) outcome = outcome.use { it.withoutSample() }
                room -= outcome.pcm16.size
            }
            log("compare voice=$id outcome=$outcome")
            TtsCompareRow(id, outcome)
        }
    }

    private fun speak(id: String, room: Int): TtsCompareOutcome {
        val answer = TtsAnswer()
        current.set(answer) // before the check, so that no cancel is missed
        if (cancelled.get()) return TtsCompareOutcome.Skipped
        var process: AutoCloseable? = null
        try {
            process = helper.start(id, room, answer::give)
        } catch (error: Exception) {
            log("compare voice=$id error=${error.javaClass.simpleName}")
            answer.give(TtsCompareOutcome.Failed)
        }
        val outcome = answer.await(timeoutMillis)
        current.set(null)
        try {
            process?.close()
        } catch (error: Exception) {
            log("compare voice=$id end error=${error.javaClass.simpleName}")
        }
        return outcome
    }
}

class VoiceSpeech(
    val loadMs: Long,
    val ttfaMs: Long,
    val synthMs: Long,
    val audioMs: Long,
    val sampleRate: Int,
    val pcm16: ByteArray,
) {
    override fun toString() = "VoiceSpeech(loadMs=$loadMs, ttfaMs=$ttfaMs, synthMs=$synthMs, audioMs=$audioMs)"
}

/** Loads a voice, speaks [sentences] one by one at normal speed and closes it. Throws when it stays silent. */
fun measureVoice(
    load: () -> SpeechSynthesizer,
    sentences: List<String>,
    /** The first speaker is used when the voice doesn't have this one. */
    speaker: Int,
    maxBytes: Int = MAX_SAMPLE_BYTES,
    nanos: () -> Long = System::nanoTime,
): VoiceSpeech {
    val start = nanos()
    return load().use { voice ->
        val loaded = nanos()
        val sid = if (speaker in 0 until voice.numSpeakers) speaker else 0
        val pieces = mutableListOf<ByteArray>()
        var firstAudio: Long? = null
        var bytes = 0L // of all speech, kept or not
        var kept = 0
        try {
            for (sentence in sentences) {
                val piece = voice.synthesizePcm16(sentence, 1f, sid)
                if (firstAudio == null && piece.isNotEmpty()) firstAudio = nanos()
                bytes += piece.size
                val room = (maxBytes - kept) / 2 * 2
                if (piece.size <= room) {
                    pieces += piece
                    kept += piece.size
                } else {
                    pieces += piece.copyOf(room)
                    kept += room
                    piece.fill(0)
                }
            }
            val done = nanos()
            check(firstAudio != null && voice.sampleRate > 0) { "the voice made no sound" }
            val pcm = ByteArray(kept)
            var offset = 0
            for (piece in pieces) {
                piece.copyInto(pcm, offset)
                offset += piece.size
            }
            VoiceSpeech(
                loadMs = (loaded - start) / 1_000_000,
                ttfaMs = (firstAudio - loaded) / 1_000_000,
                synthMs = (done - loaded) / 1_000_000,
                audioMs = bytes / 2 * 1_000 / voice.sampleRate,
                sampleRate = voice.sampleRate,
                pcm16 = pcm,
            )
        } finally {
            pieces.forEach { it.fill(0) }
        }
    }
}
