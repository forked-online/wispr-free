package online.forked.wisprfree.dictation.capture

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch

/** Plays [chunks], then blocks in read() until [unblock], like a microphone waiting for samples. */
internal class FakeSource(
    private val chunks: List<ShortArray> = emptyList(),
    private val repeatLast: Boolean = false,
    private val failOn: String? = null,
    private val failAfterUnblock: Boolean = false,
) : PcmSource {
    /** Every call except read(), in order. */
    val calls = CopyOnWriteArrayList<String>()
    val waiting = CountDownLatch(1)
    val unblock = CountDownLatch(1)
    private var index = 0

    override fun start() = record("start")

    override fun read(into: ShortArray): Int {
        if (failOn == "read") error("read")
        val chunk = if (repeatLast) chunks.last() else chunks.getOrNull(index++)
        if (chunk == null) {
            waiting.countDown()
            unblock.await()
            if (failAfterUnblock) error("read")
            return 0
        }
        chunk.copyInto(into)
        return chunk.size
    }

    override fun stop() = record("stop")
    override fun release() = record("release")

    private fun record(call: String) {
        calls += call
        if (failOn == call) error(call)
    }
}
