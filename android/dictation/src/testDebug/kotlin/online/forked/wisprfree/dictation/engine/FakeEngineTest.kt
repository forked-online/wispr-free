package online.forked.wisprfree.dictation.engine

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class FakeEngineTest {
    @get:Rule val folder = TemporaryFolder()
    private val real = object : SpeechEngine {
        override val modelId = "real"
        override fun transcribe(pcm16: ByteArray) = "real text"
        override fun close() = Unit
    }
    private val file by lazy { File(folder.root, "fake-engine.txt") }
    private val source by lazy { withFake(file, EngineSource({ "real" }, { real })) }

    @Test fun withoutTheFileTheRealEngineIsUsed() {
        assertEquals("real", source.activeModel())
        assertEquals("real text", source.load().transcribe(ByteArray(0)))
    }

    @Test fun theFileGivesTheTranscriptAndTheDelay() {
        file.writeText("50\nFirst line\nsecond 🎉")
        val engine = source.load()
        assertEquals(source.activeModel(), engine.modelId)

        val start = System.nanoTime()
        assertEquals("First line\nsecond 🎉", engine.transcribe(ByteArray(0)))
        assertTrue(System.nanoTime() - start >= 50_000_000)
    }

    @Test fun aLoadedFakeReadsTheFileAgainEachTime() {
        file.writeText("0\none")
        val engine = source.load()
        file.writeText("0\ntwo")
        assertEquals("two", engine.transcribe(ByteArray(0)))
    }

    @Test fun removingTheFileChangesTheModelSoTheRealEngineIsLoadedAgain() {
        file.writeText("0\none")
        val fake = source.activeModel()
        file.delete()
        assertEquals("fake-engine", fake)
        assertEquals("real", source.activeModel())
    }
}
