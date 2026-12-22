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

/** The recording as the helper processes see it. [close] wipes and releases it. */
interface SharedPcm : AutoCloseable {
    override fun close()
}

/**
 * Runs the same recording through each model, one at a time, in the given order. [share] makes one
 * copy for the helpers; [runModel] blocks until its model is done (a real one uses a fresh helper
 * process per model). [cancel] skips the models not started yet and calls [onCancel] to stop the
 * one in progress. When [run] returns, the array is wiped and the shared copy closed.
 */
class CompareRun(
    private val runModel: (audio: SharedPcm, modelId: String) -> CompareOutcome,
    private val share: (ByteArray) -> SharedPcm,
    private val log: (String) -> Unit = {},
    private val onCancel: () -> Unit = {},
) {
    private val cancelled = AtomicBoolean(false)

    fun cancel() {
        cancelled.set(true)
        onCancel()
    }

    fun run(pcm: ByteArray, models: List<String>): List<CompareRow> {
        var shared: SharedPcm? = null
        try {
            shared = try {
                share(pcm)
            } catch (error: Exception) {
                log("compare share error=${error.javaClass.simpleName}")
                return models.map { CompareRow(it, CompareOutcome.Failed) }
            }
            return models.map { id ->
                val outcome = if (cancelled.get()) CompareOutcome.Skipped else measure(shared, id)
                log("compare model=$id outcome=$outcome")
                CompareRow(id, outcome)
            }
        } finally {
            shared?.close()
            pcm.fill(0)
        }
    }

    private fun measure(audio: SharedPcm, id: String): CompareOutcome = try {
        runModel(audio, id)
    } catch (error: Exception) {
        log("compare model=$id error=${error.javaClass.simpleName}")
        CompareOutcome.Failed
    }
}

/** Peak resident memory of this process, from `VmHWM` in `/proc/self/status`. */
fun peakBytes(status: String): Long? = statusBytes(status, "VmHWM:")

/** Resident memory now, from `VmRSS` in a `/proc/<pid>/status`. */
fun residentBytes(status: String): Long? = statusBytes(status, "VmRSS:")

private fun statusBytes(status: String, key: String): Long? {
    val line = status.lineSequence().firstOrNull { it.startsWith(key) } ?: return null
    val parts = line.removePrefix(key).trim().split(Regex("\\s+"))
    if (parts.size != 2 || parts[1] != "kB") return null
    val kib = parts[0].toLongOrNull() ?: return null
    return if (kib > Long.MAX_VALUE / 1024) null else kib * 1024
}
