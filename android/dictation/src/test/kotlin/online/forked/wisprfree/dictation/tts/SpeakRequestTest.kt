package online.forked.wisprfree.dictation.tts

import android.content.Intent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SpeakRequestTest {
    private val speak = "online.forked.wisprfree.dictation.tts.SpeakActivity"
    private val queue = "online.forked.wisprfree.dictation.tts.QueueActivity"
    private val player = "online.forked.wisprfree.dictation.tts.PlayerActivity"

    @Test fun acceptsWhatTheManifestOffers() {
        assertEquals(SpeakRequest.SPEAK_SELECTION, speakRequest(speak, Intent.ACTION_PROCESS_TEXT, "text/plain"))
        assertEquals(SpeakRequest.SPEAK_SHARED, speakRequest(speak, Intent.ACTION_SEND, "text/plain"))
        assertEquals(SpeakRequest.QUEUE_SHARED, speakRequest(queue, Intent.ACTION_SEND, "text/plain"))
        assertEquals(SpeakRequest.SHOW_PLAYER, speakRequest(player, null, null))
    }

    /** Other apps can name the component directly and so get past the intent filters. */
    @Test fun refusesEverythingElse() {
        for ((component, action, type) in listOf(
            Triple(speak, null, null),
            Triple(speak, Intent.ACTION_VIEW, "text/plain"),
            Triple(speak, Intent.ACTION_SEND, "image/png"),
            Triple(speak, Intent.ACTION_SEND, null),
            Triple(speak, Intent.ACTION_PROCESS_TEXT, "text/html"),
            Triple(queue, Intent.ACTION_PROCESS_TEXT, "text/plain"),
            Triple(queue, Intent.ACTION_SEND, "text/html"),
            Triple(queue, null, null),
            Triple("com.example.PlayerActivity", null, null),
            Triple(null, Intent.ACTION_SEND, "text/plain"),
        )) {
            assertNull("$component $action $type", speakRequest(component, action, type))
        }
    }

    @Test fun onlyADownwardSwipeClosesTheSheet() {
        assertTrue(isSwipeDown(dx = 10f, dy = 200f, density = 2f))
        assertFalse("too short", isSwipeDown(dx = 0f, dy = 100f, density = 2f))
        assertFalse("upwards", isSwipeDown(dx = 0f, dy = -300f, density = 2f))
        assertFalse("sideways", isSwipeDown(dx = 200f, dy = 200f, density = 2f))
    }
}
