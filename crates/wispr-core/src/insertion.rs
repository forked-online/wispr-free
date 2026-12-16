use std::fmt;

use crate::text::join_parts;

/// Android may hand us a truncated copy of a very long field; writing that back
/// would destroy the rest of the draft.
const MAX_TEXT_UTF16: usize = 100_000;

#[derive(Clone, PartialEq, Eq)]
pub struct FieldSnapshot {
    pub text: String,
    pub sel_start: i32,
    pub sel_end: i32,
    pub showing_hint: bool,
}

impl fmt::Debug for FieldSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldSnapshot")
            .field("text_utf16_len", &utf16_len(&self.text))
            .field("selection", &(self.sel_start, self.sel_end))
            .field("showing_hint", &self.showing_hint)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub has_input_connection: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackReason {
    Changed,
    InvalidSelection,
    NoField,
    TextTooLong,
    EmptyTranscript,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Decision {
    CommitText {
        text: String,
    },
    SetText {
        full: String,
        cursor_utf16: u32,
    },
    Fallback {
        reason: FallbackReason,
        transcript: String,
    },
}

impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CommitText { text } => f
                .debug_struct("CommitText")
                .field("text_utf16_len", &utf16_len(text))
                .finish(),
            Self::SetText { full, cursor_utf16 } => f
                .debug_struct("SetText")
                .field("full_utf16_len", &utf16_len(full))
                .field("cursor_utf16", cursor_utf16)
                .finish(),
            Self::Fallback { reason, transcript } => f
                .debug_struct("Fallback")
                .field("reason", reason)
                .field("transcript_utf16_len", &utf16_len(transcript))
                .finish(),
        }
    }
}

/// Decides how to insert a transcript, given the field when recording started
/// and the field now (`None` if it is gone). Never touches a field that changed.
pub fn decide(
    at_start: &FieldSnapshot,
    now: Option<&FieldSnapshot>,
    transcript: &str,
    caps: Caps,
) -> Decision {
    let fallback = |reason| Decision::Fallback {
        reason,
        transcript: transcript.to_string(),
    };

    if transcript.trim().is_empty() {
        return fallback(FallbackReason::EmptyTranscript);
    }
    let Some(now) = now else {
        return fallback(FallbackReason::NoField);
    };
    if [at_start, now]
        .iter()
        .any(|field| utf16_len(effective(field).0) > MAX_TEXT_UTF16)
    {
        return fallback(FallbackReason::TextTooLong);
    }
    if effective(at_start) != effective(now) {
        return fallback(FallbackReason::Changed);
    }
    let Some((before, after)) = around_selection(now) else {
        return fallback(FallbackReason::InvalidSelection);
    };

    let joined = join_parts(before, transcript, after);
    if joined.insert.is_empty() {
        // A lone "." before punctuation is dropped; inserting "" would delete the selection.
        return fallback(FallbackReason::EmptyTranscript);
    }
    if caps.has_input_connection {
        return Decision::CommitText {
            text: joined.insert,
        };
    }
    match u32::try_from(utf16_len(&joined.prefix) + utf16_len(&joined.insert)) {
        Ok(cursor_utf16) => Decision::SetText {
            full: joined.full(),
            cursor_utf16,
        },
        Err(_) => fallback(FallbackReason::TextTooLong),
    }
}

/// Did the text land? Android's `commitText` reports nothing, so the caller
/// re-reads the field. Editors may touch trailing whitespace, so it is ignored.
pub fn verify(expected: &Decision, before: &FieldSnapshot, after: &FieldSnapshot) -> bool {
    let full = match expected {
        Decision::CommitText { text } => match around_selection(before) {
            Some((prefix, suffix)) => [prefix, text.as_str(), suffix].concat(),
            None => return false,
        },
        Decision::SetText { full, .. } => full.clone(),
        Decision::Fallback { .. } => return false,
    };
    effective(after).0.trim_end() == full.trim_end()
}

/// Text and selection with Android's special cases removed: a hint is not text,
/// and an empty field may report "no cursor" as -1.
fn effective(snapshot: &FieldSnapshot) -> (&str, i32, i32) {
    let selection = (snapshot.sel_start, snapshot.sel_end);
    if snapshot.showing_hint || (snapshot.text.is_empty() && selection == (-1, -1)) {
        ("", 0, 0)
    } else {
        (&snapshot.text, selection.0, selection.1)
    }
}

/// The text on either side of the selection, or `None` if the selection is not valid.
fn around_selection(snapshot: &FieldSnapshot) -> Option<(&str, &str)> {
    let (text, start, end) = effective(snapshot);
    if start > end {
        return None;
    }
    let from = byte_offset(text, usize::try_from(start).ok()?)?;
    let to = byte_offset(text, usize::try_from(end).ok()?)?;
    Some((text.get(..from)?, text.get(to..)?))
}

/// Android counts UTF-16 units, Rust counts UTF-8 bytes. `None` if the offset is
/// past the end or inside a surrogate pair (the middle of an emoji).
fn byte_offset(text: &str, utf16_offset: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, character) in text.char_indices() {
        if units >= utf16_offset {
            return (units == utf16_offset).then_some(byte);
        }
        units += character.len_utf16();
    }
    (units == utf16_offset).then_some(text.len())
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
