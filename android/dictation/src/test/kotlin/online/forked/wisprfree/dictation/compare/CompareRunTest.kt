package online.forked.wisprfree.dictation.compare

import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CompareRunTest {
    private val measured = CompareOutcome.Measured(text = "hello", loadMs = 900, transcribeMs = 400, peakBytes = 1_000_000)

    @Test fun runsEachModelOnceInOrderWithTheSameAudio() {
        val seen = CopyOnWriteArrayList<Pair<String, List<Byte>>>()
        val run = CompareRun({ pcm, id -> seen += id to pcm.toList(); measured })
        val rows = run.run(byteArrayOf(1, 2, 3), listOf("b", "a", "c"))
        assertEquals(listOf("b", "a", "c"), seen.map { it.first })
        assertTrue(seen.all { it.second == listOf<Byte>(1, 2, 3) })
        assertEquals(listOf("b", "a", "c"), rows.map { it.modelId })
        assertTrue(rows.all { it.outcome == measured })
    }

    @Test fun aFailingModelFailsOnlyItsOwnRow() {
        val run = CompareRun({ _, id ->
            when (id) {
                "dies" -> CompareOutcome.Failed
                "throws" -> error("binding failed")
                else -> measured
            }
        })
        val rows = run.run(byteArrayOf(1), listOf("dies", "throws", "fine"))
        assertEquals(listOf(CompareOutcome.Failed, CompareOutcome.Failed, measured), rows.map { it.outcome })
    }

    @Test fun cancelSkipsTheModelsNotStartedYet() {
        lateinit var run: CompareRun
        val started = CopyOnWriteArrayList<String>()
        run = CompareRun({ _, id -> started += id; if (id == "first") run.cancel(); measured })
        val rows = run.run(byteArrayOf(1), listOf("first", "second", "third"))
        assertEquals(listOf("first"), started)
        assertEquals(listOf(measured, CompareOutcome.Skipped, CompareOutcome.Skipped), rows.map { it.outcome })
    }

    @Test fun cancelBeforeTheStartRunsNothing() {
        val run = CompareRun({ _, _ -> error("must not run") })
        run.cancel()
        assertEquals(listOf(CompareOutcome.Skipped), run.run(byteArrayOf(1), listOf("a")).map { it.outcome })
    }

    @Test fun theAudioIsWipedAfterTheLastModelAfterCancelAndAfterAnError() {
        val done = byteArrayOf(7, 7)
        CompareRun({ _, _ -> measured }).run(done, listOf("a", "b"))
        assertEquals(listOf<Byte>(0, 0), done.toList())

        val cancelled = byteArrayOf(7, 7)
        CompareRun({ _, _ -> measured }).apply { cancel() }.run(cancelled, listOf("a"))
        assertEquals(listOf<Byte>(0, 0), cancelled.toList())

        val failed = byteArrayOf(7, 7)
        CompareRun({ _, _ -> error("x") }).run(failed, listOf("a"))
        assertEquals(listOf<Byte>(0, 0), failed.toList())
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
}
