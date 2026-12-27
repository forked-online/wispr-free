package online.forked.wisprfree.dictation.compare

import java.util.concurrent.atomic.AtomicReference

/**
 * The one comparison of voices that may be in progress, and the one sample that may play. The UI
 * numbers its commands in the order it sends them, but they can arrive in another: each counts only
 * for what came before it.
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

    /** The highest number of any command. */
    private var latest = 0L

    /** The number of the latest sample that was to play. */
    private var played = 0L

    /** Cancels the run in progress and takes the one [create] makes, or returns null when [number] is out of date. */
    @Synchronized fun start(number: Long, create: () -> TtsCompareRun): TtsCompareRun? {
        latest = maxOf(latest, number)
        if (number <= started || number < refusedBefore || isPaused()) return null
        started = number
        current.get()?.cancel()
        return create().also(current::set)
    }

    /** Wipes the samples of the runs before [number]. One in progress goes on, but brings only numbers. */
    @Synchronized fun wipeBefore(number: Long) {
        latest = maxOf(latest, number)
        refusedBefore = maxOf(refusedBefore, number)
        if (started < number) wipe()
    }

    @Synchronized fun cancelBefore(number: Long) {
        if (started < number) current.get()?.cancel()
        wipeBefore(number)
    }

    /** Calls [start] and returns true, unless a stop, another sample, a run or a wipe sent later got here first. */
    @Synchronized fun play(number: Long, start: () -> Unit): Boolean {
        if (number <= latest) return false
        latest = number
        played = number
        start()
        return true
    }

    /** Calls [silence], unless the sample that plays is newer. */
    @Synchronized fun silence(number: Long, silence: () -> Unit) {
        latest = maxOf(latest, number)
        if (played < number) silence()
    }

    /** Frees the slot, unless a newer run has it. */
    fun finish(run: TtsCompareRun) {
        current.compareAndSet(run, null)
    }
}
