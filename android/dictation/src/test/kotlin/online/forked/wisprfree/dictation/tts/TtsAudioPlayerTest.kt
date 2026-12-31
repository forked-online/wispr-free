package online.forked.wisprfree.dictation.tts

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TtsAudioPlayerTest {
    private val tracks = CopyOnWriteArrayList<FakeTrack>()
    private val lines = CopyOnWriteArrayList<String>()
    private val results = LinkedBlockingQueue<Boolean>()
    @Volatile private var instant = true
    @Volatile private var broken = false
    private val player = TtsAudioPlayer({ rate -> FakeTrack(rate).also(tracks::add) }, { it.run() }, lines::add)

    @After fun tearDown() = player.shutdown()

    @Test fun writesTheWholeSentenceInSmallPiecesAndWipesIt() {
        val pcm = ByteArray(RATE) { 5 } // half a second
        play(pcm)
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        val track = tracks.single()
        assertEquals(RATE, track.rate)
        assertArrayEquals(ByteArray(RATE) { 5 }, track.written.toByteArray().copyOf(RATE))
        assertTrue("pieces of at most 100 ms", track.largestWrite <= RATE / 10 * 2)
        assertArrayEquals(ByteArray(RATE), pcm)
    }

    @Test fun reusesTheTrackUntilTheSampleRateChanges() {
        play()
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        play()
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        assertEquals(1, tracks.size)
        play(rate = 44_100)
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        assertEquals(listOf(RATE, 44_100), tracks.map { it.rate })
        assertTrue(tracks[0].released)
    }

    @Test fun waitsUntilTheSentenceWasHeard() {
        instant = false
        play()
        awaitTrack().awaitWrites()
        assertNull(results.poll(100, TimeUnit.MILLISECONDS))
        instant = true
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
    }

    @Test fun stopCutsTheSentenceAndTheNextOnePlays() {
        instant = false
        play(ByteArray(RATE * 20))
        awaitTrack().awaitWrites()
        player.stop()
        assertTrue(tracks[0].released)
        val written = tracks[0].written.size
        assertNull("a cut sentence reports nothing", results.poll(100, TimeUnit.MILLISECONDS))
        assertEquals(written, tracks[0].written.size)
        instant = true
        play()
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        assertEquals(2, tracks.size)
    }

    @Test fun pauseHoldsTheSentenceUntilResume() {
        instant = false
        play()
        awaitTrack().awaitWrites()
        player.pause()
        assertEquals(false, tracks[0].playing)
        instant = true
        assertNull(results.poll(100, TimeUnit.MILLISECONDS))
        player.resume()
        assertEquals(true, tracks[0].playing)
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
    }

    @Test fun duckingLastsAcrossTracks() {
        player.duck(true)
        play()
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
        assertTrue(tracks[0].loudness < 1f)
        player.duck(false)
        assertEquals(1f, tracks[0].loudness)
    }

    @Test fun aBrokenOutputIsReported() {
        broken = true
        play()
        assertEquals(false, results.poll(2, TimeUnit.SECONDS))
        broken = false
        play()
        assertEquals(true, results.poll(2, TimeUnit.SECONDS))
    }

    @Test fun aTrackThatCannotPauseOrFlushIsStillReleased() {
        instant = false
        play()
        awaitTrack().awaitWrites()
        tracks[0].stubborn = true
        player.stop()
        assertTrue(tracks[0].released)
        assertEquals(2, lines.size)
        instant = true
        play()
        assertEquals("the next sentence gets a new track", true, results.poll(2, TimeUnit.SECONDS))
        assertEquals(2, tracks.size)
    }

    /** The output can stall when its device goes away; playback must not hang on it. */
    @Test fun anOutputThatNeverMovesIsReported() {
        instant = false
        play()
        assertEquals(false, results.poll(10, TimeUnit.SECONDS))
    }

    private fun play(pcm: ByteArray = ByteArray(RATE / 2) { 5 }, rate: Int = RATE) =
        player.play(pcm, rate) { results += it }

    private fun awaitTrack(): FakeTrack {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
        while (tracks.isEmpty()) {
            check(System.nanoTime() < deadline) { "no track" }
            Thread.sleep(5)
        }
        return tracks[0]
    }

    /** Takes half a second of audio, like a real buffer; plays it at once or not at all. */
    private inner class FakeTrack(val rate: Int) : PcmTrack {
        val written = CopyOnWriteArrayList<Byte>()
        @Volatile var largestWrite = 0
        @Volatile var released = false
        @Volatile var playing = false
        @Volatile var stubborn = false
        @Volatile var loudness = 1f

        override fun write(pcm16: ByteArray, offset: Int, size: Int): Int {
            check(!released)
            if (broken) return -1
            largestWrite = maxOf(largestWrite, size)
            if (!instant && written.size >= rate) return 0
            written.addAll(pcm16.asList().subList(offset, offset + size))
            return size
        }
        override val playedFrames get() = if (instant) written.size / 2 else 0
        override fun play() { playing = true }
        override fun pause() {
            if (stubborn) error("pause")
            playing = false
        }
        override fun flush() { if (stubborn) error("flush") }
        override fun setVolume(volume: Float) { loudness = volume }
        override fun release() { released = true }

        fun awaitWrites() {
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
            while (written.isEmpty()) {
                check(System.nanoTime() < deadline) { "nothing written" }
                Thread.sleep(5)
            }
        }
    }

    private companion object {
        const val RATE = 24_000
    }
}
