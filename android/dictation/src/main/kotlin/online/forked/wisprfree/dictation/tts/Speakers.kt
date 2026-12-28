package online.forked.wisprfree.dictation.tts

import online.forked.wisprfree.core.TtsSpeaker

/** "Heart · US F"; only the name when the voice's files say no more. */
fun speakerText(speaker: TtsSpeaker): String = listOfNotNull(speaker.name, speaker.detail).joinToString(" · ")

/** Speaker [id] of a voice; [numbered] names one its files don't, counting from 1. */
fun speakerFor(speakers: List<TtsSpeaker>, id: Int, numbered: (Int) -> String): TtsSpeaker =
    speakers.firstOrNull { it.id == id } ?: TtsSpeaker(id, numbered(id + 1), null, null)

/** The [count] speakers the engine reported, English ones first: only they read English text well. */
fun speakerOptions(speakers: List<TtsSpeaker>, count: Int, numbered: (Int) -> String): List<TtsSpeaker> =
    List(count) { speakerFor(speakers, it, numbered) }.sortedBy { it.language != "en" }

/** The speaker a voice reads with: the [saved] number, or the last one when that is too high. */
fun savedSpeaker(speakers: List<TtsSpeaker>, saved: Int?): TtsSpeaker? =
    speakers.getOrNull((saved ?: 0).coerceAtLeast(0).coerceAtMost(speakers.lastIndex))
