package online.forked.wisprfree.dictation.compare

import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Stands in for SharedMemory: keeps a copy and records whether it was wiped and closed. */
private class FakeShared(pcm: ByteArray) : SharedPcm {
    val bytes = pcm.copyOf()
    var closed = 0
    override fun close() {
        bytes.fill(0)
        closed++
    }
}

class CompareRunTest {
    private val measured = CompareOutcome.Measured(text = "hello", loadMs = 900, transcribeMs = 400, peakBytes = 1_000_000)
    private val shares = CopyOnWriteArrayList<FakeShared>()
    private val share: (ByteArray) -> SharedPcm = { pcm -> FakeShared(pcm).also { shares += it } }

    private fun run(runModel: (SharedPcm, String) -> CompareOutcome) = CompareRun(runModel, share)

    @Test fun runsEachModelOnceInOrderWithOneSharedCopyOfTheAudio() {
        val seen = CopyOnWriteArrayList<Pair<String, List<Byte>>>()
        val rows = run { audio, id -> seen += id to (audio as FakeShared).bytes.toList(); measured }
            .run(byteArrayOf(1, 2, 3), listOf("b", "a", "c"))
        assertEquals(listOf("b", "a", "c"), seen.map { it.first })
        assertTrue(seen.all { it.second == listOf<Byte>(1, 2, 3) })
        assertEquals(1, shares.size)
        assertEquals(listOf("b", "a", "c"), rows.map { it.modelId })
        assertTrue(rows.all { it.outcome == measured })
    }

    @Test fun aFailingModelFailsOnlyItsOwnRow() {
        val rows = run { _, id ->
            when (id) {
                "dies" -> CompareOutcome.Failed
                "throws" -> error("binding failed")
                else -> measured
            }
        }.run(byteArrayOf(1), listOf("dies", "throws", "fine"))
        assertEquals(listOf(CompareOutcome.Failed, CompareOutcome.Failed, measured), rows.map { it.outcome })
    }

    @Test fun cancelSkipsTheModelsNotStartedYet() {
        lateinit var compare: CompareRun
        val started = CopyOnWriteArrayList<String>()
        compare = run { _, id -> started += id; if (id == "first") compare.cancel(); measured }
        val rows = compare.run(byteArrayOf(1), listOf("first", "second", "third"))
        assertEquals(listOf("first"), started)
        assertEquals(listOf(measured, CompareOutcome.Skipped, CompareOutcome.Skipped), rows.map { it.outcome })
    }

    @Test fun cancelBeforeTheStartRunsNothing() {
        val compare = run { _, _ -> error("must not run") }
        compare.cancel()
        assertEquals(listOf(CompareOutcome.Skipped), compare.run(byteArrayOf(1), listOf("a")).map { it.outcome })
    }

    @Test fun theAudioAndItsSharedCopyAreWipedAndClosedOnFinishCancelAndError() {
        val done = byteArrayOf(7, 7)
        run { _, _ -> measured }.run(done, listOf("a", "b"))
        val cancelled = byteArrayOf(7, 7)
        run { _, _ -> measured }.apply { cancel() }.run(cancelled, listOf("a"))
        val failed = byteArrayOf(7, 7)
        run { _, _ -> error("x") }.run(failed, listOf("a"))
        for (array in listOf(done, cancelled, failed)) assertEquals(listOf<Byte>(0, 0), array.toList())
        assertEquals(3, shares.size)
        for (shared in shares) {
            assertEquals(1, shared.closed)
            assertEquals(listOf<Byte>(0, 0), shared.bytes.toList())
        }
    }

    @Test fun whenTheAudioCantBeSharedEveryModelFailsAndTheArrayIsStillWiped() {
        val pcm = byteArrayOf(7)
        val rows = CompareRun({ _, _ -> error("must not run") }, { error("no shared memory") }).run(pcm, listOf("a", "b"))
        assertEquals(listOf(CompareOutcome.Failed, CompareOutcome.Failed), rows.map { it.outcome })
        assertEquals(listOf<Byte>(0), pcm.toList())
    }

    @Test fun cancelAlsoStopsTheModelInProgress() {
        var stopped = 0
        val compare = CompareRun({ _, _ -> measured }, share, onCancel = { stopped++ })
        compare.cancel()
        assertEquals(1, stopped)
    }

    @Test fun theSameSharedCopyGoesToEveryModel() {
        val handed = CopyOnWriteArrayList<SharedPcm>()
        run { audio, _ -> handed += audio; measured }.run(byteArrayOf(1), listOf("a", "b"))
        assertSame(handed[0], handed[1])
    }

    @Test fun theTextNeverAppearsInLogs() {
        assertTrue("hello" !in measured.toString())
    }

    @Test fun peakMemoryComesFromVmHwm() {
        val status = "Name:\twispr\nVmPeak:\t 9000 kB\nVmHWM:\t  123456 kB\nVmRSS:\t 1 kB\n"
        assertEquals(123456L * 1024, peakBytes(status))
        assertEquals(null, peakBytes("VmRSS:\t 1 kB\n"))
        assertEquals(null, peakBytes("VmHWM:\t lots kB\n"))
        assertEquals(null, peakBytes("VmHWM:\t 99999999999999999 kB\n"))
    }

    @Test fun currentMemoryComesFromVmRss() {
        val status = "Name:\twispr\nVmHWM:\t  123456 kB\nVmRSS:\t 4567 kB\n"
        assertEquals(4567L * 1024, residentBytes(status))
        assertEquals(null, residentBytes("VmHWM:\t 1 kB\n"))
        assertEquals(null, residentBytes("VmRSS:\t 1 MB\n"))
        assertEquals(null, residentBytes("VmRSS:\t 99999999999999999 kB\n"))
    }
}
