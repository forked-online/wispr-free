package online.forked.wisprfree.dictation

import android.Manifest
import android.accessibilityservice.AccessibilityServiceInfo
import android.app.KeyguardManager
import android.app.UiAutomation
import android.content.ComponentName
import android.os.Build
import android.os.Bundle
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Condition
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.util.regex.Pattern
import online.forked.wisprfree.dictation.engine.fakeEngineFile
import online.forked.wisprfree.dictation.service.DictationAccessibilityService
import org.junit.After
import org.junit.AfterClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Dictates into the testbed app (`spikes/android-a11y/testbed`) with the real service, overlay and
 * microphone; only the recognition is fake. In the field texts below `|` is the cursor, and two
 * of them enclose the selection. Run it with `scripts/device-tests.sh`.
 */
@RunWith(AndroidJUnit4::class)
class InsertionDeviceTest {
    @Before fun startService() {
        device.wakeUp()
        shell("wm dismiss-keyguard")
        await("the phone to be unlocked") {
            true.takeUnless { context.getSystemService(KeyguardManager::class.java).isKeyguardLocked }
        }
        enableServices(otherServices + ownService)
        await("the accessibility service to start") { true.takeIf { isServiceRunning() } }
    }

    /** A new service for every test, so that a failed one leaves nothing behind. */
    @After fun stopService() {
        fakeEngineFile(context).delete()
        enableServices(otherServices)
        await("the accessibility service to stop") { true.takeUnless { isServiceRunning() } }
    }

    @Test fun emptyFieldWithAHint() {
        open("native")
        focus("native_single")
        dictate("Hello there.")
        assertInserted("native_single", "Hello there.|")
    }

    /** Like Telegram: the empty box reports its hint as text, with no hint flag and no cursor. */
    @Test fun emptyFieldReportingItsHintAsText() {
        open("native")
        focus("native_hint_as_text")
        dictate("Hello there.")
        assertInserted("native_hint_as_text", "Hello there.|")
    }

    @Test fun cursorInTheMiddleOfADraft() {
        open("native")
        select("native_multiline", "Hello world|, see you soon")
        dictate("And friends.")
        assertInserted("native_multiline", "Hello world and friends|, see you soon")
    }

    @Test fun selectionIsReplaced() {
        open("native")
        select("native_multiline", "Hello |world|, see you soon")
        dictate("Everyone.")
        assertInserted("native_multiline", "Hello everyone|, see you soon")
    }

    @Test fun cursorBetweenTwoEmoji() {
        open("native")
        select("native_emoji", "Party 🎉|🎉 tonight")
        dictate("Big 🎂 cake")
        assertInserted("native_emoji", "Party 🎉 big 🎂 cake |🎉 tonight")
    }

    @Test fun composeEmptyField() {
        open("compose")
        focus("compose_empty")
        dictate("Hello there.")
        assertInserted("compose_empty", "Hello there.|")
    }

    @Test fun composeCursorInTheMiddleOfADraft() {
        open("compose")
        select("compose_prefilled", "Hello world|, see you soon")
        dictate("And friends.")
        assertInserted("compose_prefilled", "Hello world and friends|, see you soon")
    }

    @Test fun webTextarea() {
        open("web")
        focus("web_textarea")
        dictate("Hello there.")
        assertInserted("web_textarea", "Hello there.|")
    }

    /** Web editors may refuse or restyle the text. Then it must be on the card and the clipboard. */
    @Test fun webContenteditableInsertsAtTheCursorOrCopies() {
        val transcript = uniqueTranscript()
        open("web")
        focus("web_contenteditable")
        await("the bubble") { overlay("bubble") }
        val before = node("web_contenteditable")
        val text = plainText(before)
        val cursor = before.textSelectionStart
        assertTrue("cursor $cursor", cursor in 0..text.length && cursor == before.textSelectionEnd)
        val atTheCursor = Regex(
            Regex.escape(text.take(cursor)) + " ?" + Regex.escape(transcript) + " ?" + Regex.escape(text.drop(cursor)),
        )

        dictate(transcript)
        await("the bubble or the card") { overlay("bubble") ?: overlay("transcript") }
        val card = overlay("transcript")
        val after = plainText(node("web_contenteditable")).trimEnd()
        if (card == null) {
            assertTrue("inserted, but the field has: $after", after.matches(atTheCursor))
            return
        }
        assertEquals(transcript, card.text)
        val mayHaveLanded = overlay("reason")?.text == context.getString(R.string.insert_problem_unconfirmed)
        assertTrue(
            "copied, but the field has: $after",
            after == text.trimEnd() || (mayHaveLanded && after.matches(atTheCursor)),
        )
        assertClipboard(transcript)
    }

    @Test fun passwordFieldHasNoBubble() = assertBubbleGoes("native", "native_single", "native_password")
    @Test fun composePasswordFieldHasNoBubble() = assertBubbleGoes("compose", "compose_empty", "compose_password")
    @Test fun webPasswordFieldHasNoBubble() = assertBubbleGoes("web", "web_textarea", "web_password")

    @Test fun sensitiveFieldHasNoBubble() {
        assumeTrue("needs Android 14", Build.VERSION.SDK_INT >= 34)
        open("native")
        focus("native_sensitive")
        assertNull("bubble", device.wait(Until.findObject(By.res(context.packageName, "bubble")), NO_BUBBLE_MILLIS))
        focus("native_single")
        await("the bubble on an ordinary field") { overlay("bubble") }
    }

    /** Android sends no event for this; the service has to look by itself. */
    @Test fun bubbleGoesWhenASensitiveFieldIsFocused() {
        assumeTrue("needs Android 14", Build.VERSION.SDK_INT >= 34)
        assertBubbleGoes("native", "native_single", "native_sensitive")
    }

    @Test fun editWhileTranscribingIsKeptAndTheTranscriptCopied() {
        val transcript = uniqueTranscript()
        open("native")
        select("native_multiline", "Hello world|, see you soon")
        dictate(transcript, delayMillis = 5_000)
        await("the spinner") { overlay("busy") }
        field("native_multiline").text = "Edited by hand"

        assertEquals(transcript, await("the card") { overlay("transcript") }.text)
        assertEquals(context.getString(R.string.insert_problem_field_changed), overlay("reason")?.text)
        assertEquals("Edited by hand|", marked(node("native_multiline")))
        tap("close")
        await("the bubble") { overlay("bubble") }
        assertClipboard(transcript)
    }

    @Test fun cancelInsertsNothing() {
        fakeEngine("Must not appear.")
        open("native")
        select("native_multiline", "Hello world|, see you soon")
        tap("bubble")
        tap("cancel")
        await("the bubble") { overlay("bubble") }
        assertEquals("Hello world|, see you soon", marked(node("native_multiline")))
    }

    @Test fun switchingFieldsWhileRecordingDiscards() {
        fakeEngine("Must not appear.")
        open("native")
        select("native_multiline", "Hello world|, see you soon")
        tap("bubble")
        await("the recording") { overlay("confirm") }
        focus("native_single")
        await("the bubble") { overlay("bubble") }
        assertEquals("|", marked(node("native_single")))
        assertEquals("Hello world, see you soon", plainText(node("native_multiline")))
    }

    private fun fakeEngine(transcript: String, delayMillis: Long = 0) =
        fakeEngineFile(context).writeText("$delayMillis\n$transcript")

    /** Taps the bubble and ✓ for the focused field. */
    private fun dictate(transcript: String, delayMillis: Long = 0) {
        fakeEngine(transcript, delayMillis)
        tap("bubble")
        tap("confirm")
    }

    private fun assertInserted(id: String, expected: String) {
        await("the bubble or the card") { overlay("bubble") ?: overlay("transcript") }
        assertNull("copied instead: ${overlay("reason")?.text}", overlay("transcript"))
        assertEquals(expected, marked(node(id)))
    }

    private fun assertBubbleGoes(screen: String, ordinary: String, guarded: String) {
        open(screen)
        focus(ordinary)
        await("the bubble on an ordinary field") { overlay("bubble") }
        focus(guarded)
        assertTrue(
            "the bubble is still there",
            device.wait(Until.gone(By.res(context.packageName, "bubble")), TIMEOUT_MILLIS),
        )
    }

    /** Only the app in front may read the clipboard, so the testbed pastes it. */
    private fun assertClipboard(expected: String) {
        open("native")
        focus("native_single")
        assertTrue("paste refused", node("native_single").performAction(AccessibilityNodeInfo.ACTION_PASTE))
        await("the pasted text") { node("native_single").takeUnless { it.isShowingHintText } }
        assertEquals("$expected|", marked(node("native_single")))
    }

    private fun open(screen: String) {
        shell("am start -W -S -n $TESTBED/.MainActivity --es screen $screen")
    }

    private fun focus(id: String) {
        field(id).click()
        await("focus in $id") { node(id).takeIf { it.isFocused } }
    }

    private fun select(id: String, marked: String) {
        focus(id)
        val parts = marked.split('|')
        val start = parts[0].length
        val end = if (parts.size == 3) start + parts[1].length else start
        val selection = Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, start)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, end)
        }
        assertTrue("selection refused", node(id).performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection))
        await("$id to be: $marked") { true.takeIf { marked(node(id)) == marked } }
    }

    /** Compose and web fields have a bare id, native ones have the package in front. */
    private fun field(id: String): UiObject2 =
        await("field $id") { device.findObject(By.res(Pattern.compile("($TESTBED:id/)?$id"))) }

    private fun node(id: String): AccessibilityNodeInfo = field(id).accessibilityNodeInfo

    private fun plainText(node: AccessibilityNodeInfo): String =
        if (node.isShowingHintText) "" else node.text?.toString().orEmpty().replace('\u00a0', ' ')

    private fun marked(node: AccessibilityNodeInfo): String {
        val text = plainText(node)
        val start = node.textSelectionStart
        val end = node.textSelectionEnd
        return when {
            text.isEmpty() -> "|"
            start !in 0..end || end > text.length -> "$text (cursor $start..$end)"
            start == end -> text.replaceRange(start, end, "|")
            else -> text.replaceRange(start, end, "|${text.substring(start, end)}|")
        }
    }

    private fun overlay(id: String): UiObject2? = device.findObject(By.res(context.packageName, id))

    private fun tap(id: String) = await("button $id") { overlay(id) }.click()

    /** Differs in every run, so that an old clipboard can't pass the test. */
    private fun uniqueTranscript() = "dictated words ${System.currentTimeMillis()}"

    private fun <T : Any> await(what: String, find: () -> T?): T {
        val condition = Condition<UiDevice, T?> {
            try {
                find()
            } catch (_: StaleObjectException) {
                null // the screen changed in between; look again
            }
        }
        return checkNotNull(device.wait(condition, TIMEOUT_MILLIS)) { "timed out waiting for $what" }
    }

    companion object {
        private const val TESTBED = "online.forked.wispr.testbed"
        private const val SETTING = "enabled_accessibility_services"
        private const val TIMEOUT_MILLIS = 10_000L
        private const val NO_BUBBLE_MILLIS = 2_000L

        private val context = InstrumentationRegistry.getInstrumentation().targetContext
        private val ownService =
            ComponentName(context, DictationAccessibilityService::class.java).flattenToString()

        private val device: UiDevice by lazy {
            Configurator.getInstance()
                // By default UiAutomation turns every accessibility service off.
                .setUiAutomationFlags(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES)
                .setWaitForIdleTimeout(1_000)
            UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
        }

        private lateinit var servicesBefore: List<String>

        /** Without any Wispr Free, so that only the bubble under test shows. */
        private val otherServices get() = servicesBefore.filterNot { it.startsWith("online.forked.wispr") }

        @BeforeClass @JvmStatic fun prepare() {
            servicesBefore = enabledServices().filterNot { it.startsWith("${context.packageName}/") }
            assertTrue("install the testbed: scripts/device-tests.sh does it", shell("pm path $TESTBED").isNotBlank())
            shell("pm grant ${context.packageName} ${Manifest.permission.RECORD_AUDIO}")
        }

        @AfterClass @JvmStatic fun restoreServices() {
            enableServices(servicesBefore)
            assertEquals("accessibility services after the tests", servicesBefore, enabledServices())
        }

        private fun shell(command: String): String = device.executeShellCommand(command)

        private fun enabledServices() =
            shell("settings get secure $SETTING").trim().split(':').filter { '/' in it } // unset prints "null"

        private fun enableServices(services: List<String>) {
            shell(
                if (services.isEmpty()) "settings delete secure $SETTING"
                else "settings put secure $SETTING ${services.joinToString(":")}",
            )
        }

        private fun isServiceRunning() = context.getSystemService(AccessibilityManager::class.java)
            .getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK)
            .any { it.resolveInfo.serviceInfo.packageName == context.packageName }
    }
}
