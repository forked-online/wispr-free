package online.forked.wisprfree

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

class SystemStatusTest {
  private val app = "online.forked.wisprfree"
  private val service = "online.forked.wisprfree.dictation.service.DictationAccessibilityService"

  @Test
  fun findsTheServiceInItsLongAndShortForm() {
    assertEquals(true, isServiceEnabled("$app/$service", app, service))
    assertEquals(
      true,
      isServiceEnabled("$app/.dictation.service.DictationAccessibilityService", app, service)
    )
    assertEquals(true, isServiceEnabled("com.other/.Reader:$app/$service", app, service))
  }

  @Test
  fun ignoresOtherServicesAndBrokenEntries() {
    for (setting in listOf(
      null, "", ":", "null", app, service, "$app/", "$app/.Other", "$app/${service}2",
      "com.other/$service", "com.other/.dictation.service.DictationAccessibilityService",
    )) {
      assertEquals("$setting", false, isServiceEnabled(setting, app, service))
    }
  }

  // Rust and TypeScript read the same fixture, so this covers the way from Kotlin to the UI.
  @Test
  fun statusMatchesTheSharedJsonFixture() {
    val status = statusFields(
      accessibilityEnabled = true,
      microphone = "notAsked",
      batteryUnrestricted = false,
      manufacturer = "Vivo",
      androidVersion = 36,
      freeBytes = 52613349376,
      appRamBytes = 312475648,
    )
    val json = status.entries.joinToString(",", "{", "}") { (key, value) ->
      "\"$key\":" + if (value is String) "\"$value\"" else "$value"
    }
    assertEquals(File("../../../../fixtures/system-status.json").readText().trim(), json)
  }

  @Test
  fun opensOnlyTheVoicesAndOnlyForAFreshLaunch() {
    assertEquals("tts", openTab("tts", fromHistory = false))
    assertEquals("opened again from the recent apps", null, openTab("tts", fromHistory = true))
    for (extra in listOf(null, "", "stt", "ai", "https://example.com")) {
      assertEquals("$extra", null, openTab(extra, fromHistory = false))
    }
  }

  @Test
  fun unknownAppRamIsSentAsNull() {
    val status = statusFields(
      accessibilityEnabled = true,
      microphone = "granted",
      batteryUnrestricted = true,
      manufacturer = "vivo",
      androidVersion = 36,
      freeBytes = 1,
      appRamBytes = null,
    )
    assertEquals(true, status.containsKey("appRamBytes"))
    assertEquals(null, status["appRamBytes"])
  }
}
