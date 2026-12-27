package online.forked.wisprfree.dictation.compare

import java.util.concurrent.atomic.AtomicReference

/**
 * The one comparison of voices that may be in progress. Rust numbers runs, cancels and wipes in the
 * order the user made them, but they can arrive in another: each counts only for the runs before it.
 */
class TtsCompareSlot(
    /** The app is not in front, so nobody would see a run that starts now. */
    private val isPaused: () -> Boolean,
    /** Wipes the samples. */
    private val wipe: () -> Unit,
) {
    private val current = AtomicReference<TtsCompareRun?>(null)

    /** The number of the latest run that started. */
    private var started = 0L

    /** Runs below this number were cancelled or wiped, whether they arrived yet or not. */
    private var refusedBefore = 0L

    /** Cancels the run in progress and takes the one [create] makes, or returns null when [number] is out of date. */
    @Synchronized fun start(number: Long, create: () -> TtsCompareRun): TtsCompareRun? {
        if (number <= started || number < refusedBefore || isPaused()) return null
        started = number
        current.get()?.cancel()
        return create().also(current::set)
    }

    /** Wipes the samples of the runs before [number]. One in progress goes on, but brings only numbers. */
    @Synchronized fun wipeBefore(number: Long) {
        refusedBefore = maxOf(refusedBefore, number)
        if (started < number) wipe()
    }

    @Synchronized fun cancelBefore(number: Long) {
        if (started < number) current.get()?.cancel()
        wipeBefore(number)
    }

    /** Frees the slot, unless a newer run has it. */
    fun finish(run: TtsCompareRun) {
        current.compareAndSet(run, null)
    }
}
