package online.forked.wisprfree.dictation.engine

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import online.forked.wisprfree.core.BindException
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EngineHolderTest {
    private val log = CopyOnWriteArrayList<String>()
    @Volatile private var active: String? = "m1"
    @Volatile private var onLoad: () -> Unit = {}
    @Volatile private var onTranscribe: () -> String = { "ok" }
    @Volatile private var onClose: () -> Unit = {}
    private val scheduler = FakeScheduler()
    private val holder = EngineHolder({ active }, { load() }, Executor { it.run() }, delayScheduler = scheduler)

    @After fun tearDown() = holder.shutdown()

    @Test fun loadsOnceAndZeroesTheAudio() {
        val audio = ByteArray(4) { 7 }
        holder.warmUp()
        assertEquals(TranscriptionResult.Text("ok"), transcribe(audio))
        assertArrayEquals(ByteArray(4), audio)
        assertEquals(TranscriptionResult.Text("ok"), transcribe())
        assertEquals(listOf("load m1"), log)
    }

    @Test fun closesTheOldModelBeforeLoadingTheNewOne() {
        transcribe()
        active = "m2"
        transcribe()
        assertEquals(listOf("load m1", "close m1", "load m2"), log)
    }

    @Test fun noActiveModel() {
        active = null
        assertFalse(holder.hasActiveModel())
        val audio = ByteArray(4) { 7 }
        assertEquals(TranscriptionResult.NoModel, transcribe(audio))
        assertArrayEquals(ByteArray(4), audio)
        assertEquals(emptyList<String>(), log)
    }

    @Test fun loadFailureZeroesTheAudioAndIsRetried() {
        onLoad = { error("load") }
        holder.warmUp()
        val audio = ByteArray(4) { 7 }
        assertTrue(transcribe(audio) is TranscriptionResult.Failed)
        assertArrayEquals(ByteArray(4), audio)
        onLoad = {}
        assertEquals(TranscriptionResult.Text("ok"), transcribe())
    }

    @Test fun mapsBindingErrors() {
        onTranscribe = { throw BindException.NoSpeech() }
        assertEquals(TranscriptionResult.NothingHeard, transcribe())
        onTranscribe = { throw BindException.ModelNotInstalled() }
        assertEquals(TranscriptionResult.NoModel, transcribe())
    }

    @Test fun errorsDoNotStopTheWorker() {
        onTranscribe = { error("transcribe") }
        val audio = ByteArray(4) { 7 }
        assertTrue(transcribe(audio) is TranscriptionResult.Failed)
        assertArrayEquals(ByteArray(4), audio)
        onTranscribe = { "ok" }
        assertEquals(TranscriptionResult.Text("ok"), transcribe())
    }

    @Test fun missingAudioIsAFailureNotSilence() =
        assertTrue(transcribe(null) is TranscriptionResult.Failed)

    @Test fun trimMemoryClosesAndTheNextCallReloads() {
        transcribe()
        holder.trimMemory()
        transcribe()
        assertEquals(listOf("load m1", "close m1", "load m1"), log)
    }

    @Test fun releasesTenSecondsAfterTranscription() {
        transcribe()
        scheduler.advanceBy(9_999)
        assertEquals(listOf("load m1"), log)
        scheduler.advanceBy(1)
        transcribe()
        assertEquals(listOf("load m1", "close m1", "load m1"), log)
    }

    @Test fun newDictationCancelsPendingRelease() {
        transcribe()
        scheduler.advanceBy(9_000)
        holder.warmUp()
        transcribe()
        scheduler.advanceBy(1_000)
        transcribe()
        assertEquals(listOf("load m1"), log)
    }

    @Test fun cancellationCanScheduleReleaseWithoutTranscription() {
        holder.warmUp()
        transcribe()
        holder.releaseAfterUse()
        scheduler.awaitSchedules(2)
        scheduler.advanceBy(10_000)
        transcribe()
        assertEquals(listOf("load m1", "close m1", "load m1"), log)
    }

    @Test fun modelIsKeptWhileTranscriptionIsRunning() {
        transcribe()
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val completed = CountDownLatch(1)
        onTranscribe = { started.countDown(); finish.await(); "ok" }
        holder.transcribe({ ByteArray(2) }) { completed.countDown() }
        assertTrue(started.await(2, TimeUnit.SECONDS))
        scheduler.advanceBy(20_000)
        assertEquals(listOf("load m1"), log)
        finish.countDown()
        assertTrue(completed.await(2, TimeUnit.SECONDS))
        scheduler.advanceBy(10_000)
        transcribe()
        assertEquals(listOf("load m1", "close m1", "load m1"), log)
    }

    @Test fun deletingTheActiveModelReleasesTheLoadedEngine() {
        transcribe()
        active = null
        assertEquals(TranscriptionResult.NoModel, transcribe(ByteArray(4) { 7 }))
        assertEquals(listOf("load m1", "close m1"), log)
        active = "m1"
        assertEquals(TranscriptionResult.Text("ok"), transcribe())
        assertEquals(listOf("load m1", "close m1", "load m1"), log)
    }

    @Test fun warmUpWithNoActiveModelReleasesTheLoadedEngine() {
        transcribe()
        active = null
        holder.warmUp()
        assertEquals(TranscriptionResult.NoModel, transcribe())
        assertEquals(listOf("load m1", "close m1"), log)
    }

    @Test fun tapAfterDeletionReleasesTheLoadedEngine() {
        val closed = CountDownLatch(1)
        onClose = { closed.countDown() }
        transcribe()
        active = null
        assertFalse(holder.hasActiveModel())
        assertTrue(closed.await(2, TimeUnit.SECONDS))
    }

    @Test fun closeErrorDoesNotEscapeTheWorker() {
        val escaped = CopyOnWriteArrayList<Throwable>()
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { _, error -> escaped += error }
        try {
            transcribe()
            onClose = { error("close") }
            holder.trimMemory()
            assertEquals(TranscriptionResult.Text("ok"), transcribe())
            assertEquals(emptyList<Throwable>(), escaped)
        } finally {
            Thread.setDefaultUncaughtExceptionHandler(previous)
        }
    }

    @Test fun shutdownDropsTheLateResultClosesAndEndsTheThread() {
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val closed = CountDownLatch(1)
        val results = LinkedBlockingQueue<TranscriptionResult>()
        var worker: Thread? = null
        onTranscribe = { worker = Thread.currentThread(); started.countDown(); finish.await(); "late" }
        onClose = { closed.countDown() }
        holder.transcribe({ ByteArray(2) }) { results += it }
        assertTrue(started.await(2, TimeUnit.SECONDS))
        holder.shutdown()
        finish.countDown()
        assertTrue(closed.await(2, TimeUnit.SECONDS))
        worker!!.join(2000)
        assertFalse("worker thread still running", worker!!.isAlive)
        assertNull(results.poll())
        holder.transcribe({ ByteArray(2) }) { results += it }
        assertNull(results.poll())
    }

    @Test fun resultTextIsNotPrinted() =
        assertFalse(TranscriptionResult.Text("secret").toString().contains("secret"))

    private fun transcribe(audio: ByteArray? = ByteArray(2)): TranscriptionResult {
        val results = LinkedBlockingQueue<TranscriptionResult>()
        holder.transcribe({ audio }) { results += it }
        return checkNotNull(results.poll(2, TimeUnit.SECONDS)) { "no result" }
    }

    private fun load(): SpeechEngine {
        onLoad()
        val id = active!!
        log += "load $id"
        return object : SpeechEngine {
            override val modelId = id
            override fun transcribe(pcm16: ByteArray) = onTranscribe()
            override fun close() { log += "close $id"; onClose() }
        }
    }

    private class FakeScheduler : EngineHolder.DelayScheduler {
        private data class Entry(val at: Long, val task: () -> Unit, @Volatile var cancelled: Boolean = false)
        private val entries = mutableListOf<Entry>()
        private val lock = Any()
        private var now = 0L
        private val scheduled = LinkedBlockingQueue<Unit>()

        override fun schedule(delayMillis: Long, task: () -> Unit): EngineHolder.ScheduledTask {
            val entry = synchronized(lock) {
                Entry(now + delayMillis, task).also(entries::add)
            }
            scheduled.offer(Unit)
            return EngineHolder.ScheduledTask { entry.cancelled = true }
        }

        fun awaitSchedules(count: Int) {
            repeat(count) {
                check(scheduled.poll(2, TimeUnit.SECONDS) != null) { "expected $count scheduled releases" }
            }
        }

        fun advanceBy(millis: Long) {
            val due = synchronized(lock) {
                now += millis
                entries.filter { !it.cancelled && it.at <= now }.toList()
            }
            due.forEach { entry ->
                entry.cancelled = true
                entry.task()
            }
        }
    }
}
