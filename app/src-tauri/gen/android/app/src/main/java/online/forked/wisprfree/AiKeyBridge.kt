package online.forked.wisprfree

import online.forked.wisprfree.core.AiProvider
import online.forked.wisprfree.core.BindException

/** Wire names shared with `wispr_core::rewrite::Provider` and `app/src/api.ts`. */
internal fun parseAiProvider(name: String): AiProvider? = when (name) {
  "openrouter" -> AiProvider.OPEN_ROUTER
  "opencode-go" -> AiProvider.OPEN_CODE_GO
  else -> null
}

/**
 * Plain outcome of testing the saved API key via UniFFI `list_models`.
 * Never carries the key or raw exception text.
 */
internal sealed interface KeyTestOutcome {
  data class Ok(val models: List<String>) : KeyTestOutcome
  data class Error(val error: String, val status: Int? = null) : KeyTestOutcome
}

internal fun mapKeyTestException(error: Throwable): KeyTestOutcome.Error = when (error) {
  is BindException.NoKey -> KeyTestOutcome.Error("noKey")
  is BindException.BadKey -> KeyTestOutcome.Error("badKey")
  is BindException.Offline -> KeyTestOutcome.Error("offline")
  is BindException.Timeout -> KeyTestOutcome.Error("timeout")
  is BindException.Provider -> KeyTestOutcome.Error("provider", error.status.takeIf { it in 0..65535 })
  is BindException.Empty -> KeyTestOutcome.Error("empty")
  is BindException.TooLarge -> KeyTestOutcome.Error("tooLarge")
  is BindException.Disabled -> KeyTestOutcome.Error("disabled")
  else -> KeyTestOutcome.Error("failed")
}

internal fun runKeyTest(
  provider: AiProvider,
  loadKey: () -> String?,
  fetchModels: (AiProvider, String) -> List<String>,
): KeyTestOutcome {
  val key = try {
    loadKey()?.trim().orEmpty()
  } catch (_: Exception) {
    return KeyTestOutcome.Error("failed")
  }
  if (key.isEmpty()) return KeyTestOutcome.Error("noKey")
  return try {
    val models = fetchModels(provider, key)
    if (models.isEmpty()) KeyTestOutcome.Error("empty") else KeyTestOutcome.Ok(models)
  } catch (error: Exception) {
    mapKeyTestException(error)
  }
}

/** Deterministic JSON for contract fixture verification on the JVM without Android's JSONObject. */
internal fun KeyTestOutcome.toJson(): String = when (this) {
  is KeyTestOutcome.Ok -> {
    val list = models.joinToString(",", "[", "]") { jsonQuote(it) }
    "{\"ok\":true,\"models\":$list}"
  }
  is KeyTestOutcome.Error -> buildString {
    append("{\"ok\":false,\"error\":")
    append(jsonQuote(error))
    if (status != null) {
      append(",\"status\":")
      append(status)
    }
    append('}')
  }
}

private fun jsonQuote(value: String): String = buildString(value.length + 2) {
  append('"')
  for (ch in value) {
    when (ch) {
      '\\' -> append("\\\\")
      '"' -> append("\\\"")
      '\b' -> append("\\b")
      '\u000C' -> append("\\f")
      '\n' -> append("\\n")
      '\r' -> append("\\r")
      '\t' -> append("\\t")
      else -> if (ch < ' ') {
        append("\\u")
        append(ch.code.toString(16).padStart(4, '0'))
      } else {
        append(ch)
      }
    }
  }
  append('"')
}
