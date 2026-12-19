package online.forked.wisprfree.dictation.compare

import java.util.concurrent.atomic.AtomicBoolean

/** "Compare on your phone" (#93): what one model did with the shared recording. */
sealed interface CompareOutcome {
    data class Measured(val text: String, val loadMs: Long, val transcribeMs: Long, val peakBytes: Long?) : CompareOutcome {
        override fun toString() = "Measured(loadMs=$loadMs, transcribeMs=$transcribeMs, peakBytes=$peakBytes)" // never what was said
    }

    /** The helper process crashed, timed out or reported an error. */
    data object Failed : CompareOutcome

    /** Cancelled before this model started. */
    data object Skipped : CompareOutcome
}

data class CompareRow(val modelId: String, val outcome: CompareOutcome)

/**
 * Runs the same recording through each model, one at a time, in the given order. [runModel] blocks
 * until its model is done; a real one uses a fresh helper process per model. [cancel] takes effect
 * before the next model. The audio is wiped when [run] returns, whatever happened.
 */
class CompareRun(
    private val runModel: (pcm: ByteArray, modelId: String) -> CompareOutcome,
    private val log: (String) -> Unit = {},
) {
    private val cancelled = AtomicBoolean(false)

    fun cancel() = cancelled.set(true)

    fun run(pcm: ByteArray, models: List<String>): List<CompareRow> = try {
        models.map { id ->
            val outcome = if (cancelled.get()) CompareOutcome.Skipped else measure(pcm, id)
            log("compare model=$id outcome=$outcome")
            CompareRow(id, outcome)
        }
    } finally {
        pcm.fill(0)
    }

    private fun measure(pcm: ByteArray, id: String): CompareOutcome = try {
        runModel(pcm, id)
    } catch (error: Exception) {
        log("compare model=$id error=${error.javaClass.simpleName}")
        CompareOutcome.Failed
    }
}

/** Peak resident memory of this process, from `VmHWM` in `/proc/self/status`. */
fun peakBytes(status: String): Long? {
    val line = status.lineSequence().firstOrNull { it.startsWith("VmHWM:") } ?: return null
    val parts = line.removePrefix("VmHWM:").trim().split(Regex("\\s+"))
    if (parts.size != 2 || parts[1] != "kB") return null
    val kib = parts[0].toLongOrNull() ?: return null
    return if (kib > Long.MAX_VALUE / 1024) null else kib * 1024
}
