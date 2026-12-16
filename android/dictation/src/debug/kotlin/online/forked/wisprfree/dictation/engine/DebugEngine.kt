package online.forked.wisprfree.dictation.engine

import android.content.Context
import java.io.File

/** The instrumented tests write this file: the delay in milliseconds, a line break, the transcript. */
fun fakeEngineFile(context: Context) = File(context.dataDir, "fake-engine.txt")

/** The real engine, unless [fakeEngineFile] exists. */
fun engineSource(context: Context) = withFake(fakeEngineFile(context), realEngine(context))

internal fun withFake(file: File, real: EngineSource) = EngineSource(
    activeModel = { if (file.exists()) FakeEngine.ID else real.activeModel() },
    load = { if (file.exists()) FakeEngine(file) else real.load() },
)

/** Ignores the audio. Reads the file every time, because the service may keep the engine loaded. */
private class FakeEngine(private val file: File) : SpeechEngine {
    override val modelId = ID

    override fun transcribe(pcm16: ByteArray): String {
        val (delayMillis, transcript) = file.readText().split('\n', limit = 2)
        Thread.sleep(delayMillis.toLong())
        return transcript
    }

    override fun close() = Unit

    companion object {
        const val ID = "fake-engine"
    }
}
