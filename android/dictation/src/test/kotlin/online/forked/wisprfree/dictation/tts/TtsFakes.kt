package online.forked.wisprfree.dictation.tts

import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.dictation.engine.EngineHolder

/** Time moves only when a test says so. */
class FakeTtsScheduler : EngineHolder.DelayScheduler {
    private class Entry(val at: Long, val task: () -> Unit, var cancelled: Boolean = false)
    private val entries = mutableListOf<Entry>()
    private var now = 0L

    @Synchronized override fun schedule(delayMillis: Long, task: () -> Unit): EngineHolder.ScheduledTask {
        val entry = Entry(now + delayMillis, task).also(entries::add)
        return EngineHolder.ScheduledTask { synchronized(this) { entry.cancelled = true } }
    }

    fun advanceBy(millis: Long) {
        val due = synchronized(this) {
            now += millis
            entries.filter { !it.cancelled && it.at <= now }.onEach { it.cancelled = true }
        }
        due.forEach { it.task() }
    }
}

/** Stands in for the main thread: posted work runs on the test's thread, when the test asks. */
class MainQueue : java.util.concurrent.Executor {
    private val tasks = LinkedBlockingQueue<Runnable>()

    override fun execute(task: Runnable) { tasks += task }

    fun runUntil(what: String, condition: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (!condition()) {
            check(System.nanoTime() < deadline) { "timed out waiting for: $what" }
            tasks.poll(10, TimeUnit.MILLISECONDS)?.run()
        }
    }

    fun runPending() { while (true) (tasks.poll() ?: return).run() }
}
