package online.forked.wisprfree

import java.io.File
import online.forked.wisprfree.core.AiProvider
import online.forked.wisprfree.core.BindException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class AiKeyBridgeTest {
  @Test
  fun parsesKnownProvidersAndRejectsUnknownOnes() {
    assertEquals(AiProvider.OPEN_ROUTER, parseAiProvider("openrouter"))
    assertEquals(AiProvider.OPEN_CODE_GO, parseAiProvider("opencode-go"))
    for (bad in listOf("", "openai", "OpenRouter", "opencode", "other")) {
      assertNull(bad, parseAiProvider(bad))
    }
  }

  @Test
  fun returnsNoKeyWithoutCallingProviderWhenVaultIsEmpty() {
    for (stored in listOf(null, "", "   \n\t ")) {
      var called = false
      val outcome = runKeyTest(
        provider = AiProvider.OPEN_ROUTER,
        loadKey = { stored },
        fetchModels = { _, _ ->
          called = true
          listOf("openai/gpt-4o-mini")
        },
      )
      assertEquals(KeyTestOutcome.Error("noKey"), outcome)
      assertFalse(called)
    }
  }

  @Test
  fun passesTrimmedStoredKeyAndReturnsModelsWithoutExposingKey() {
    val secret = "sk-or-test-secret-value"
    var seenProvider: AiProvider? = null
    var seenKey: String? = null
    val outcome = runKeyTest(
      provider = AiProvider.OPEN_CODE_GO,
      loadKey = { "  $secret\n" },
      fetchModels = { provider, key ->
        seenProvider = provider
        seenKey = key
        listOf("model/a", "model/b")
      },
    )
    assertEquals(AiProvider.OPEN_CODE_GO, seenProvider)
    assertEquals(secret, seenKey)
    assertEquals(KeyTestOutcome.Ok(listOf("model/a", "model/b")), outcome)
    assertFalse(outcome.toJson().contains(secret))
  }

  @Test
  fun mapsEveryBindExceptionToAPlainErrorKind() {
    val secret = "sk-never-leak-this"
    val cases = listOf(
      BindException.NoKey() to KeyTestOutcome.Error("noKey"),
      BindException.BadKey() to KeyTestOutcome.Error("badKey"),
      BindException.Offline() to KeyTestOutcome.Error("offline"),
      BindException.Timeout() to KeyTestOutcome.Error("timeout"),
      BindException.Provider(429) to KeyTestOutcome.Error("provider", 429),
      BindException.Provider(-1) to KeyTestOutcome.Error("provider", null),
      BindException.Empty() to KeyTestOutcome.Error("empty"),
      BindException.TooLarge() to KeyTestOutcome.Error("tooLarge"),
      BindException.Disabled() to KeyTestOutcome.Error("disabled"),
      BindException.Failed("contains $secret") to KeyTestOutcome.Error("failed"),
      IllegalStateException("contains $secret") to KeyTestOutcome.Error("failed"),
    )
    for ((error, expected) in cases) {
      val outcome = runKeyTest(
        provider = AiProvider.OPEN_ROUTER,
        loadKey = { secret },
        fetchModels = { _, _ -> throw error },
      )
      assertEquals(expected, outcome)
      assertFalse(outcome.toJson().contains(secret))
    }
  }

  @Test
  fun returnsEmptyWhenProviderReturnsNoModelsAndFailedWhenVaultThrows() {
    assertEquals(
      KeyTestOutcome.Error("empty"),
      runKeyTest(AiProvider.OPEN_ROUTER, { "sk-ok" }, { _, _ -> emptyList() }),
    )
    assertEquals(
      KeyTestOutcome.Error("failed"),
      runKeyTest(AiProvider.OPEN_ROUTER, { throw IllegalStateException("keystore error") }, { _, _ -> listOf("m") }),
    )
  }

  // Rust and TypeScript read the same fixture, so this covers the wire shape from Kotlin to the UI.
  @Test
  fun keyTestOutcomeMatchesTheSharedJsonFixture() {
    val outcomes = listOf(
      KeyTestOutcome.Ok(listOf("openai/gpt-4o-mini", "anthropic/claude-3.5-haiku")),
      KeyTestOutcome.Error("provider", 429),
    )
    val json = outcomes.joinToString(",", "[", "]") { it.toJson() }
    assertEquals(File("../../../../fixtures/ai-key-test.json").readText().trim(), json)
  }
}
