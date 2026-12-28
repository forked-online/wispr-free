package online.forked.wisprfree.dictation.tts

import online.forked.wisprfree.core.TtsSpeaker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SpeakersTest {
    private val dora = TtsSpeaker(0, "Dora", "ES F", "es")
    private val heart = TtsSpeaker(1, "Heart", "US F", "en")
    private val third = TtsSpeaker(2, "Voice 3", null, null)
    private val emma = TtsSpeaker(3, "Emma", "UK F", "en")
    private val all = listOf(dora, heart, third, emma)
    private val numbered = { number: Int -> "Voice $number" }

    @Test fun namesASpeakerWithItsAccentWhenKnown() {
        assertEquals("Heart · US F", speakerText(heart))
        assertEquals("Voice 3", speakerText(third))
        assertEquals("Heart", speakerFor(all, 1, numbered).name)
        assertEquals("not in the list", "Voice 9", speakerFor(all, 8, numbered).name)
        assertEquals("no list at all", "Voice 1", speakerFor(emptyList(), 0, numbered).name)
    }

    @Test fun theMenuStartsWithEnglishAndKeepsTheNumbers() {
        assertEquals(listOf(heart, emma, dora, third), speakerOptions(all, 4, numbered))
        assertEquals(
            "the engine knows more speakers than the files name",
            listOf("Heart", "Emma", "Dora", "Voice 3", "Voice 5"),
            speakerOptions(all, 5, numbered).map { it.name },
        )
        assertEquals(listOf(4), speakerOptions(all, 5, numbered).map { it.id }.takeLast(1))
        assertEquals(listOf(heart, dora), speakerOptions(all, 2, numbered))
        assertEquals(listOf("Voice 1", "Voice 2"), speakerOptions(emptyList(), 2, numbered).map { it.name })
    }

    /** The menu is built on the main thread, and an imported voice can claim any number. */
    @Test fun neverListsMoreThan256Speakers() {
        for (count in listOf(257, 1_000_000, Int.MAX_VALUE)) {
            val options = speakerOptions(all, count, numbered)
            assertEquals("$count", 256, options.size)
            assertEquals(listOf(heart, emma), options.take(2))
        }
        assertEquals(emptyList<TtsSpeaker>(), speakerOptions(all, -1, numbered))
    }

    /** The engine uses its last speaker for a number that is too high. */
    @Test fun theSavedSpeakerIsTheOneTheEngineWouldUse() {
        assertEquals(dora, savedSpeaker(all, null))
        assertEquals(third, savedSpeaker(all, 2))
        assertEquals(emma, savedSpeaker(all, 99))
        assertNull(savedSpeaker(emptyList(), 2))
    }
}
