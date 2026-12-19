# 0004 — Text insertion strategy

- **Status:** accepted 2026-11-23. The app compatibility matrix is filled in by spikes AP-S5 (commitText) and AP-S6 (SET_TEXT).
- **Evidence:** `research/android-platform.md`; AOSP `android.accessibilityservice.InputMethod`, `getCurrentInputConnection()`, `commitText`, and `AccessibilityServiceInfo.FLAG_INPUT_METHOD_EDITOR` were verified in the AOSP mirror on 2026-11-23.

## Decision
At record start, snapshot the focused `AccessibilityNodeInfo` (identity, text, selection, `isShowingHintText`). After transcription, call `refresh()` and decide in this order:

1. **Revalidate:** `node.equals(snapshot)` (node id + window id; never the hidden `getSourceNodeId`), still focused, still editable, text and selection unchanged. If any check fails, use **Copy fallback**.
2. **Primary, API 33+:** `InputMethod.getCurrentInputConnection()?.commitText(spacedTranscript, 1, null)` inserts at the cursor or replaces the selection and keeps formatting.
3. **Secondary:** `ACTION_SET_TEXT` with the full spliced text, passed as a **plain `String`** (Compose reads it with `getString`; a non-String `CharSequence` clears the field). Then `ACTION_SET_SELECTION` to put the cursor after the insert. Treat the text as empty when `isShowingHintText()` is true.
4. **Fallback (amended 2026-12-16, user decision):** copy the transcript to the clipboard automatically and show a transcript sheet that says so, with a Copy button to copy again. The clipboard is never written when insertion succeeds.

   **Amended 2026-12-18 (user decision, #88):** the copy is no longer marked with `ClipDescription.EXTRA_IS_SENSITIVE`. Keyboards hide sensitive clips, so Gboard showed the transcript as `*****` on the user's phone.
5. **Hint reported as text (2026-12-18, #88):** some apps (Telegram, confirmed in its `EditTextBoldCursor`; WhatsApp inferred) report the hint of an empty box as text, without the hint flag and without a cursor (-1/-1). Only in that case the snapshot asks the input connection's `getSurroundingText`; if it is empty, the box counts as empty (text "", cursor 0). Boxes that report a cursor never cause that blocking call. No app names or hint word lists.

## Invariants (tests enforce these)
- Never write to a field other than the snapshotted one. Never send or submit.
- Spacing and punctuation joins (transcript vs. neighbouring text) are computed in `wispr-core` and shared with desktop.
- Android selection offsets are **UTF-16 code units**. The core must bounds-check them and reject any offset that splits a surrogate pair. Rejected input goes to the fallback; it never panics.
- No field content is logged, ever.
