package online.forked.wisprfree.dictation.tts

import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.TtsEngine
import online.forked.wisprfree.core.SpeakerChoice
import online.forked.wisprfree.core.TtsSettings
import online.forked.wisprfree.core.TtsSettingsPatch
import online.forked.wisprfree.core.activateTtsModel
import online.forked.wisprfree.core.activeTtsModel
import online.forked.wisprfree.core.installedTtsModels
import online.forked.wisprfree.core.prepareTtsSentences
import online.forked.wisprfree.core.ttsModelSpeakers
import online.forked.wisprfree.core.ttsSettings
import online.forked.wisprfree.core.updateTtsSettings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Proves that Kotlin reaches the Rust code; the rules themselves are tested in Rust. */
class TtsBindingSmokeTest {
    @get:Rule val folder = TemporaryFolder()
    private val root get() = folder.root.path

    @Test fun cleansAndSplitsText() {
        assertEquals(
            listOf("Merged number one hundred thirty one.", "All the tests pass now."),
            prepareTtsSentences("# Merged #131\n\nAll the **tests** pass now.", true),
        )
        assertEquals(emptyList<String>(), prepareTtsSentences(" \n", true))
        assertEquals(listOf("Code block skipped."), prepareTtsSentences("```\na\nb\n```", true))
    }

    /** Kokoro reads only words of its lexicon; a changed sample could bring in one it lacks. */
    @Test fun thePreviewSampleIsReadAsWritten() {
        assertEquals(
            "Hello! Here is how your agent updates will sound on your phone.",
            prepareTtsSentences(PREVIEW_TEXT, true).joinToString(" "),
        )
    }

    @Test fun textCutByTheQueueSaysSo() {
        val queue = TtsQueue().apply { replace("All the tests pass now. ".repeat(10_000)) }
        assertEquals("Text truncated.", prepareTtsSentences(queue.current!!, true).last().takeLast(15))
    }

    @Test fun savesSettings() {
        assertEquals(TtsSettings(1f, true, emptyMap()), ttsSettings(root))
        val changed = TtsSettings(1.75f, false, mapOf("supertonic-tts-int8" to 4))
        updateTtsSettings(root, TtsSettingsPatch(speed = 1.75f))
        updateTtsSettings(root, TtsSettingsPatch(cleanMarkdown = false))
        val all = updateTtsSettings(root, TtsSettingsPatch(speaker = SpeakerChoice("supertonic-tts-int8", 4)))
        assertEquals(changed, all)
        assertEquals(changed, ttsSettings(root))
        assertThrows(BindException.Failed::class.java) { updateTtsSettings(root, TtsSettingsPatch(speed = 9f)) }
        assertEquals(changed, ttsSettings(root))
    }

    @Test fun reportsThatNoVoiceIsInstalled() {
        assertNull(activeTtsModel(root))
        assertEquals(emptyList<Any>(), installedTtsModels(root))
        assertThrows(BindException.NoActiveModel::class.java) { TtsEngine.load(root) }
        assertThrows(BindException.ModelNotInstalled::class.java) { activateTtsModel(root, "../x") }
        assertEquals(emptyList<Any>(), ttsModelSpeakers(root, "../x"))
    }

    /** Runs only with `WISPR_TTS_ROOT=<models root>`, a folder with a downloaded active voice. */
    @Test fun aRealVoiceSpeaks() {
        val real = System.getenv("WISPR_TTS_ROOT")
        assumeTrue(real != null)
        RustSpeechSynthesizer(TtsEngine.load(real!!)).use { voice ->
            val pcm = voice.synthesizePcm16("All the tests pass now.", 1.5f, voice.numSpeakers - 1)
            assertEquals(0, pcm.size % 2)
            assertTrue("more than half a second", pcm.size > voice.sampleRate)
        }
    }
}
