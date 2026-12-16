use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use wispr_core::audio::AudioBuffer;
use wispr_core::insertion as core_insertion;
use wispr_core::manifest::ModelManifest;
use wispr_core::store::ModelStore;
use wispr_core::transcribe::Session;
use wispr_core::CoreError;

/// No `Debug`: it would print the text in the user's field.
#[derive(Clone, uniffi::Record)]
pub struct FieldSnapshot {
    pub text: String,
    pub sel_start: i32,
    pub sel_end: i32,
    pub showing_hint: bool,
}
impl From<FieldSnapshot> for core_insertion::FieldSnapshot {
    fn from(value: FieldSnapshot) -> Self {
        Self {
            text: value.text,
            sel_start: value.sel_start,
            sel_end: value.sel_end,
            showing_hint: value.showing_hint,
        }
    }
}
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct Caps {
    pub has_input_connection: bool,
}
impl From<Caps> for core_insertion::Caps {
    fn from(value: Caps) -> Self {
        Self {
            has_input_connection: value.has_input_connection,
        }
    }
}
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FallbackReason {
    Changed,
    InvalidSelection,
    NoField,
    TextTooLong,
    EmptyTranscript,
}
impl From<core_insertion::FallbackReason> for FallbackReason {
    fn from(value: core_insertion::FallbackReason) -> Self {
        match value {
            core_insertion::FallbackReason::Changed => Self::Changed,
            core_insertion::FallbackReason::InvalidSelection => Self::InvalidSelection,
            core_insertion::FallbackReason::NoField => Self::NoField,
            core_insertion::FallbackReason::TextTooLong => Self::TextTooLong,
            core_insertion::FallbackReason::EmptyTranscript => Self::EmptyTranscript,
        }
    }
}
impl From<FallbackReason> for core_insertion::FallbackReason {
    fn from(value: FallbackReason) -> Self {
        match value {
            FallbackReason::Changed => Self::Changed,
            FallbackReason::InvalidSelection => Self::InvalidSelection,
            FallbackReason::NoField => Self::NoField,
            FallbackReason::TextTooLong => Self::TextTooLong,
            FallbackReason::EmptyTranscript => Self::EmptyTranscript,
        }
    }
}

/// No `Debug`: it would print what the user said.
#[derive(Clone, uniffi::Enum)]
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
impl From<core_insertion::Decision> for Decision {
    fn from(value: core_insertion::Decision) -> Self {
        match value {
            core_insertion::Decision::CommitText { text } => Self::CommitText { text },
            core_insertion::Decision::SetText { full, cursor_utf16 } => {
                Self::SetText { full, cursor_utf16 }
            }
            core_insertion::Decision::Fallback { reason, transcript } => Self::Fallback {
                reason: reason.into(),
                transcript,
            },
        }
    }
}
impl From<Decision> for core_insertion::Decision {
    fn from(value: Decision) -> Self {
        match value {
            Decision::CommitText { text } => Self::CommitText { text },
            Decision::SetText { full, cursor_utf16 } => Self::SetText { full, cursor_utf16 },
            Decision::Fallback { reason, transcript } => Self::Fallback {
                reason: reason.into(),
                transcript,
            },
        }
    }
}

#[derive(Debug, Error, uniffi::Error)]
pub enum BindError {
    #[error("no active model")]
    NoActiveModel,
    #[error("model is not installed")]
    ModelNotInstalled,
    #[error("no speech detected")]
    NoSpeech,
    #[error("invalid audio")]
    InvalidAudio,
    // Not named `message`: that clashes with `Throwable.message` in Kotlin.
    #[error("{detail}")]
    Failed { detail: String },
}

fn map_error(error: CoreError) -> BindError {
    match error {
        CoreError::NoSpeech => BindError::NoSpeech,
        CoreError::InvalidAudio => BindError::InvalidAudio,
        CoreError::ModelNotInstalled(_) => BindError::ModelNotInstalled,
        // Listed one by one so that a new core error has to be mapped here.
        CoreError::InvalidManifest(_)
        | CoreError::Io(_)
        | CoreError::ChecksumMismatch
        | CoreError::Transcription(_)
        | CoreError::TooLarge { .. }
        | CoreError::Cancelled
        | CoreError::Http(_)
        | CoreError::Truncated { .. }
        | CoreError::ModelInUse(_)
        | CoreError::UnknownModel(_) => BindError::Failed {
            detail: error.to_string(),
        },
    }
}

#[uniffi::export]
pub fn decide(
    at_start: FieldSnapshot,
    now: Option<FieldSnapshot>,
    transcript: String,
    caps: Caps,
) -> Decision {
    core_insertion::decide(
        &at_start.into(),
        now.map(Into::into).as_ref(),
        &transcript,
        caps.into(),
    )
    .into()
}

#[uniffi::export]
pub fn verify(expected: Decision, before: FieldSnapshot, after: FieldSnapshot) -> bool {
    core_insertion::verify(&expected.into(), &before.into(), &after.into())
}

#[uniffi::export]
pub fn active_model(root: String) -> Option<String> {
    let manifest = ModelManifest::bundled().ok()?;
    ModelStore::new(root)
        .active(&manifest)
        .map(|entry| entry.id().to_string())
}

/// One loaded model. Loading takes seconds, so keep it for many dictations.
/// `transcribe_pcm16` blocks; call it from a worker thread.
#[derive(uniffi::Object)]
pub struct Engine {
    model_id: String,
    session: Mutex<Session<wispr_core::sherpa::SherpaTranscriber>>,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn load(root: String) -> std::result::Result<Arc<Self>, BindError> {
        let manifest = ModelManifest::bundled().map_err(map_error)?;
        let store = ModelStore::new(root);
        let entry = store.active(&manifest).ok_or(BindError::NoActiveModel)?;
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
        let threads = NonZeroU8::new(u8::try_from(threads).unwrap_or(1)).unwrap_or(NonZeroU8::MIN);
        let transcriber = wispr_core::sherpa::SherpaTranscriber::load(&store, entry, threads)
            .map_err(map_error)?;
        let model_id = entry.id().to_string();
        Ok(Arc::new(Self {
            model_id,
            session: Mutex::new(Session::new(transcriber)),
        }))
    }

    pub fn model_id(&self) -> String {
        self.model_id.clone()
    }

    /// Accepts little-endian 16 kHz mono PCM16; audio past 120 seconds is truncated.
    pub fn transcribe_pcm16(&self, pcm: Vec<u8>) -> std::result::Result<String, BindError> {
        let mut buffer = AudioBuffer::new();
        buffer.push_le_bytes(&pcm).map_err(map_error)?;
        let session = self.session.lock().map_err(|_| BindError::Failed {
            detail: "recognizer unavailable".into(),
        })?;
        session.finish(buffer).map_err(map_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        name: String,
        start: Field,
        now: Option<Field>,
        transcript: String,
        input_connection: bool,
        expect: Expect,
    }
    #[derive(Deserialize)]
    struct Field {
        text: String,
        selection: (i32, i32),
        #[serde(default)]
        hint: bool,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Expect {
        Commit { commit: String },
        Set { set: String, cursor_utf16: u32 },
        Fallback { fallback: String },
    }
    impl Field {
        fn snapshot(&self) -> FieldSnapshot {
            FieldSnapshot {
                text: self.text.clone(),
                sel_start: self.selection.0,
                sel_end: self.selection.1,
                showing_hint: self.hint,
            }
        }
    }
    fn format_decision(value: Decision) -> String {
        match value {
            Decision::CommitText { text } => format!("commit {text:?}"),
            Decision::SetText { full, cursor_utf16 } => format!("set {full:?} at {cursor_utf16}"),
            Decision::Fallback { reason, .. } => format!("fallback {reason:?}"),
        }
    }

    #[test]
    fn insertion_fixtures_round_trip_through_exported_decide() {
        let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
            "../../wispr-core/tests/fixtures/insertion.json"
        ))
        .unwrap();
        let mut failures = Vec::new();
        for fixture in fixtures {
            let start = fixture.start.snapshot();
            let now = fixture.now.unwrap_or(fixture.start).snapshot();
            let got = format_decision(decide(
                start,
                Some(now),
                fixture.transcript,
                Caps {
                    has_input_connection: fixture.input_connection,
                },
            ));
            let expected = match fixture.expect {
                Expect::Commit { commit } => format!("commit {commit:?}"),
                Expect::Set { set, cursor_utf16 } => format!("set {set:?} at {cursor_utf16}"),
                Expect::Fallback { fallback } => format!("fallback {fallback}"),
            };
            if got != expected {
                failures.push(format!("{}: expected {expected}, got {got}", fixture.name));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn failures_keep_their_cause() {
        let error = map_error(CoreError::Transcription("engine unavailable".into()));
        assert_eq!(
            error.to_string(),
            "transcription failed: engine unavailable"
        );
    }

    #[test]
    fn engine_load_empty_root_reports_no_active_model() {
        let root = tempfile::tempdir().unwrap();
        assert!(matches!(
            Engine::load(root.path().to_string_lossy().into_owned()),
            Err(BindError::NoActiveModel)
        ));
    }

    #[test]
    fn active_model_ignores_an_active_entry_missing_from_disk() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("active-model.json"),
            r#"{"version":1,"id":"moonshine-tiny-en-v2"}"#,
        )
        .unwrap();
        assert_eq!(
            active_model(root.path().to_string_lossy().into_owned()),
            None
        );
    }
}

uniffi::setup_scaffolding!();
