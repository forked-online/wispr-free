package online.forked.wisprfree.dictation.session

enum class RewriteMode { Stt, Generate, Polish }

data class RewriteInput(val mode: RewriteMode, val spoken: String, val context: String) {
    override fun toString() = "RewriteInput(mode=$mode, spokenLength=${spoken.length}, contextLength=${context.length})"
}

enum class RewriteFailure {
    DISABLED,
    NO_KEY,
    BAD_KEY,
    OFFLINE,
    TIMEOUT,
    PROVIDER,
    EMPTY,
    TOO_LARGE,
    FIELD_UNAVAILABLE,
    OTHER,
}

class RewriteException(val kind: RewriteFailure) : Exception(kind.name)

fun interface RewriteCall {
    fun rewrite(input: RewriteInput): String
}

data class RewriteOutcome(val text: String, val failure: RewriteFailure?, val explanation: String) {
    override fun toString() = "RewriteOutcome(textLength=${text.length}, failure=$failure)"
}

fun rewriteInput(mode: RewriteMode, spoken: String, fieldText: String): RewriteInput = RewriteInput(
    mode = mode,
    spoken = spoken,
    context = if (mode == RewriteMode.Generate) fieldText.takeLast(2_000) else "",
)

fun rewriteOutcome(spoken: String, result: Result<String>): RewriteOutcome = result.fold(
    onSuccess = { text ->
        if (text.isBlank()) fallback(spoken, RewriteFailure.EMPTY) else RewriteOutcome(text, null, "")
    },
    onFailure = { error ->
        fallback(spoken, (error as? RewriteException)?.kind ?: RewriteFailure.OTHER)
    },
)

fun executeRewrite(input: RewriteInput, rewriter: RewriteCall): RewriteOutcome = try {
    rewriteOutcome(input.spoken, Result.success(rewriter.rewrite(input)))
} catch (error: Exception) {
    rewriteOutcome(input.spoken, Result.failure(error))
}

private fun fallback(spoken: String, failure: RewriteFailure): RewriteOutcome = RewriteOutcome(
    spoken,
    failure,
    when (failure) {
        RewriteFailure.DISABLED -> "AI writing is off. Inserted what you said."
        RewriteFailure.NO_KEY -> "Add your AI key to rewrite text. Inserted what you said."
        RewriteFailure.BAD_KEY -> "The AI key was rejected. Inserted what you said."
        RewriteFailure.OFFLINE -> "Couldn’t reach the AI service. Inserted what you said."
        RewriteFailure.TIMEOUT -> "The AI service took too long. Inserted what you said."
        RewriteFailure.PROVIDER -> "The AI service couldn’t complete this. Inserted what you said."
        RewriteFailure.EMPTY -> "The AI service returned no text. Inserted what you said."
        RewriteFailure.TOO_LARGE -> "The AI response was too large. Inserted what you said."
        RewriteFailure.FIELD_UNAVAILABLE -> "The text field is no longer active. Inserted what you said."
        RewriteFailure.OTHER -> "Couldn’t rewrite the text. Inserted what you said."
    },
)

/** Restores only if the field still contains the exact value written by this action. */
fun undoText(original: String, inserted: String, current: String?): String? =
    if (current == inserted) original else null

enum class GestureAction { TAP, HOLD_MENU, DRAG }

fun classifyGesture(durationMillis: Long, movedPastSlop: Boolean): GestureAction = when {
    movedPastSlop -> GestureAction.DRAG
    durationMillis >= HOLD_MILLIS -> GestureAction.HOLD_MENU
    else -> GestureAction.TAP
}

const val HOLD_MILLIS = 400L
