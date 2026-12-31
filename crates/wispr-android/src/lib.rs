use std::collections::HashMap;
use std::num::NonZeroU8;
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use wispr_core::audio::AudioBuffer;
use wispr_core::insertion as core_insertion;
use wispr_core::manifest::{
    Engine as EngineSpec, ModelEntry, ModelId, ModelKind, ModelManifest, Status,
};
use wispr_core::profiles::{AiSettings as CoreAiSettings, Profile as CoreProfile, ProfileStore};
use wispr_core::rewrite as core_rewrite;
use wispr_core::sherpa::SherpaTranscriber;
use wispr_core::sherpa_tts::{f32_to_pcm16_le, SherpaTts, TtsSynthesizer};
use wispr_core::store::ModelStore;
use wispr_core::tinyasr_stt::TinyAsrTranscriber;
use wispr_core::transcribe::{Session, Transcriber};
use wispr_core::tts_prefs::{
    TtsSettings as CoreTtsSettings, TtsSettingsPatch as CoreTtsSettingsPatch, TtsSettingsStore,
};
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum AiProvider {
    OpenRouter,
    OpenCodeGo,
}
impl From<core_rewrite::Provider> for AiProvider {
    fn from(value: core_rewrite::Provider) -> Self {
        match value {
            core_rewrite::Provider::OpenRouter => Self::OpenRouter,
            core_rewrite::Provider::OpenCodeGo => Self::OpenCodeGo,
        }
    }
}
impl From<AiProvider> for core_rewrite::Provider {
    fn from(value: AiProvider) -> Self {
        match value {
            AiProvider::OpenRouter => Self::OpenRouter,
            AiProvider::OpenCodeGo => Self::OpenCodeGo,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum RewriteMode {
    Generate,
    Polish,
}
impl From<RewriteMode> for core_rewrite::Mode {
    fn from(value: RewriteMode) -> Self {
        match value {
            RewriteMode::Generate => Self::Generate,
            RewriteMode::Polish => Self::Polish,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct AiProfile {
    pub id: String,
    pub name: String,
    pub guardrails: String,
    pub model: Option<String>,
    /// The display colour: the saved one, or the palette entry for this position.
    pub color: String,
}
impl AiProfile {
    fn new(index: usize, value: CoreProfile) -> Self {
        Self {
            color: value.display_color(index).to_owned(),
            id: value.id,
            name: value.name,
            guardrails: value.guardrails,
            model: value.model,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct AiSettings {
    pub enabled: bool,
    pub provider: AiProvider,
    pub active: String,
    pub profiles: Vec<AiProfile>,
}
impl From<CoreAiSettings> for AiSettings {
    fn from(value: CoreAiSettings) -> Self {
        Self {
            enabled: value.enabled,
            provider: value.provider.into(),
            active: value.active,
            profiles: value
                .profiles
                .into_iter()
                .enumerate()
                .map(|(index, profile)| AiProfile::new(index, profile))
                .collect(),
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
    #[error("AI writing is off")]
    Disabled,
    #[error("no API key")]
    NoKey,
    #[error("the API key was rejected")]
    BadKey,
    #[error("offline")]
    Offline,
    #[error("timed out")]
    Timeout,
    #[error("provider returned status {status}")]
    Provider { status: i32 },
    #[error("empty answer")]
    Empty,
    #[error("response is too large")]
    TooLarge,
}

fn map_rewrite_error(error: core_rewrite::RewriteError) -> BindError {
    match error {
        core_rewrite::RewriteError::Disabled => BindError::Disabled,
        core_rewrite::RewriteError::NoKey => BindError::NoKey,
        core_rewrite::RewriteError::BadKey => BindError::BadKey,
        core_rewrite::RewriteError::Offline => BindError::Offline,
        core_rewrite::RewriteError::Timeout => BindError::Timeout,
        core_rewrite::RewriteError::Provider(status) => BindError::Provider {
            status: i32::from(status),
        },
        core_rewrite::RewriteError::Empty => BindError::Empty,
        core_rewrite::RewriteError::TooLarge { .. } => BindError::TooLarge,
    }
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
        | CoreError::Synthesis(_)
        | CoreError::WrongModelKind
        | CoreError::InvalidTtsSettings(_)
        | CoreError::TooLarge { .. }
        | CoreError::Cancelled
        | CoreError::Http(_)
        | CoreError::Truncated { .. }
        | CoreError::UnknownModel(_)
        | CoreError::InvalidProfiles(_) => BindError::Failed {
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
pub fn profiles(root: String) -> AiSettings {
    ProfileStore::new(root).load().into()
}

/// Selects a saved profile for the dictation service's profile chip.
#[uniffi::export]
pub fn set_active_profile(root: String, id: String) -> std::result::Result<AiSettings, BindError> {
    ProfileStore::new(root)
        .set_active(&id)
        .map(Into::into)
        .map_err(map_error)
}

#[uniffi::export]
pub fn list_models(
    provider: AiProvider,
    key: String,
) -> std::result::Result<Vec<String>, BindError> {
    core_rewrite::list_models(provider.into(), &key).map_err(map_rewrite_error)
}

#[uniffi::export]
pub fn rewrite(
    root: String,
    key: String,
    mode: RewriteMode,
    spoken: String,
    context: String,
) -> std::result::Result<String, BindError> {
    let settings = ProfileStore::new(&root).load();
    if !settings.enabled {
        return Err(BindError::Disabled);
    }
    let profile = settings.active_profile().ok_or_else(|| BindError::Failed {
        detail: "no active profile".into(),
    })?;
    let session = core_rewrite::session_id(Path::new(&root));
    core_rewrite::rewrite(
        settings.provider,
        &key,
        &session,
        profile,
        mode.into(),
        &spoken,
        &context,
    )
    .map_err(map_rewrite_error)
}

/// A downloaded model as the hold menu shows it.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct InstalledModel {
    pub id: String,
    /// The list's display name, or the id when it gives none.
    pub name: String,
    /// One of the drawings the overlay has (`bird`, `moon`, `deva`, `tamil`, `globe`).
    pub icon: Option<String>,
    pub testing: bool,
    /// Time the last "Compare on your phone" took to transcribe or, for a voice, to speak.
    pub measured_ms: Option<u64>,
    pub active: bool,
}

/// Downloaded speech-to-text models, those of the bundled list first, then ones it no longer has.
/// Voices are left out: dictation can't use them.
#[uniffi::export]
pub fn installed_models(root: String) -> Vec<InstalledModel> {
    let measured = wispr_core::compare::load(Path::new(&root));
    let mut models = installed_of(root, ModelKind::Stt);
    for model in &mut models {
        model.measured_ms = measured
            .iter()
            .find(|m| m.id == model.id)
            .map(|m| m.transcribe_ms);
    }
    models
}

/// Downloaded voices, in the same order.
#[uniffi::export]
pub fn installed_tts_models(root: String) -> Vec<InstalledModel> {
    let measured = wispr_core::tts_compare::load(Path::new(&root));
    let mut models = installed_of(root, ModelKind::Tts);
    for model in &mut models {
        model.measured_ms = measured
            .iter()
            .find(|m| m.id == model.id)
            .map(|m| m.synth_ms);
    }
    models
}

fn installed_of(root: String, kind: ModelKind) -> Vec<InstalledModel> {
    let Ok(manifest) = ModelManifest::bundled() else {
        return Vec::new();
    };
    let store = ModelStore::new(root);
    let active = store
        .active_for(&manifest, kind)
        .map(|entry| entry.id().clone());
    store
        .installed_for(&manifest, kind)
        .iter()
        .filter_map(|id| store.entry(&manifest, id))
        .map(|entry| {
            // Older installs saved the engine and files, before entries carried presentation data.
            // The list may have reused the id for the other kind, whose name would be wrong here.
            let bundled = manifest
                .models()
                .iter()
                .find(|model| model.id() == entry.id() && model.kind() == kind);
            InstalledModel {
                id: entry.id().to_string(),
                name: entry
                    .name()
                    .or_else(|| bundled.and_then(ModelEntry::name))
                    .unwrap_or(entry.id().as_str())
                    .to_owned(),
                icon: entry
                    .icon()
                    .or_else(|| bundled.and_then(ModelEntry::icon))
                    .map(|icon| icon.as_str().to_owned()),
                testing: entry.status() == Status::Testing,
                measured_ms: None,
                active: active.as_ref() == Some(entry.id()),
            }
        })
        .collect()
}

/// Makes a downloaded model the one dictation uses; it loads on the next dictation.
#[uniffi::export]
pub fn activate_model(root: String, id: String) -> std::result::Result<(), BindError> {
    activate_of(root, ModelKind::Stt, id)
}

/// Makes a downloaded voice the one that reads aloud; it loads with the next sentence.
#[uniffi::export]
pub fn activate_tts_model(root: String, id: String) -> std::result::Result<(), BindError> {
    activate_of(root, ModelKind::Tts, id)
}

fn activate_of(root: String, kind: ModelKind, id: String) -> std::result::Result<(), BindError> {
    let manifest = ModelManifest::bundled().map_err(map_error)?;
    let id = ModelId::try_from(id).map_err(|_| BindError::ModelNotInstalled)?;
    ModelStore::new(root)
        .activate_for(&manifest, kind, &id)
        .map_err(map_error)
}

#[uniffi::export]
pub fn active_model(root: String) -> Option<String> {
    active_of(root, ModelKind::Stt)
}

#[uniffi::export]
pub fn active_tts_model(root: String) -> Option<String> {
    active_of(root, ModelKind::Tts)
}

fn active_of(root: String, kind: ModelKind) -> Option<String> {
    let manifest = ModelManifest::bundled().ok()?;
    ModelStore::new(root)
        .active_for(&manifest, kind)
        .map(|entry| entry.id().to_string())
}

/// Cleans text for speech and splits it into the sentences to read one after the other.
/// Empty when there is nothing to speak.
#[uniffi::export]
pub fn prepare_tts_sentences(raw: String, clean_markdown: bool) -> Vec<String> {
    wispr_core::tts_text::prepare_for_speech(&raw, clean_markdown)
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TtsSettings {
    pub speed: f32,
    pub clean_markdown: bool,
    /// The speaker chosen for each voice, by model id; 0 for those not listed.
    pub speakers: HashMap<String, i32>,
}
impl From<CoreTtsSettings> for TtsSettings {
    fn from(value: CoreTtsSettings) -> Self {
        Self {
            speed: value.speed,
            clean_markdown: value.clean_markdown,
            speakers: value.speakers.into_iter().collect(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SpeakerChoice {
    pub model_id: String,
    pub speaker: i32,
}

/// What one tap changes; the rest stays as it is.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct TtsSettingsPatch {
    /// 0.5 to 2.5; anything else is refused.
    #[uniffi(default = None)]
    pub speed: Option<f32>,
    #[uniffi(default = None)]
    pub clean_markdown: Option<bool>,
    #[uniffi(default = None)]
    pub speaker: Option<SpeakerChoice>,
}
impl From<TtsSettingsPatch> for CoreTtsSettingsPatch {
    fn from(value: TtsSettingsPatch) -> Self {
        Self {
            speed: value.speed,
            clean_markdown: value.clean_markdown,
            speaker: value.speaker.map(|it| (it.model_id, it.speaker)),
        }
    }
}

#[uniffi::export]
pub fn tts_settings(root: String) -> TtsSettings {
    TtsSettingsStore::new(root).load().into()
}

/// Changes what `patch` names, safely also while another process does the same. Returns all settings.
#[uniffi::export]
pub fn update_tts_settings(
    root: String,
    patch: TtsSettingsPatch,
) -> std::result::Result<TtsSettings, BindError> {
    TtsSettingsStore::new(root)
        .update(&patch.into())
        .map(Into::into)
        .map_err(map_error)
}

/// One speaker of a voice; the rules for its words are in `wispr_core::tts_speakers`.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct TtsSpeaker {
    pub id: i32,
    /// "Heart", or "Voice 4" when the voice's files don't say.
    pub name: String,
    /// "US F"
    pub detail: Option<String>,
    pub language: Option<String>,
}

/// The speakers of a downloaded voice, in the engine's order; empty when they can't be read.
#[uniffi::export]
pub fn tts_model_speakers(root: String, id: String) -> Vec<TtsSpeaker> {
    let (Ok(manifest), Ok(id)) = (ModelManifest::bundled(), ModelId::try_from(id)) else {
        return Vec::new();
    };
    let store = ModelStore::new(root);
    store
        .entry(&manifest, &id)
        .and_then(|entry| wispr_core::tts_speakers::tts_model_speakers(&store, &entry).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|speaker| TtsSpeaker {
            id: speaker.id,
            name: speaker.name,
            detail: speaker.detail,
            language: speaker.language,
        })
        .collect()
}

/// One loaded model. Loading takes seconds, so keep it for many dictations.
/// `transcribe_pcm16` blocks; call it from a worker thread.
#[derive(uniffi::Object)]
pub struct Engine {
    model_id: String,
    session: Mutex<Session<Box<dyn Transcriber>>>,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn load(root: String) -> std::result::Result<Arc<Self>, BindError> {
        let manifest = ModelManifest::bundled().map_err(map_error)?;
        let store = ModelStore::new(root);
        let entry = store.active(&manifest).ok_or(BindError::NoActiveModel)?;
        Self::open(&store, &entry)
    }

    /// Any installed model, active or not: "Compare on your phone" loads each in turn.
    #[uniffi::constructor]
    pub fn load_model(root: String, model_id: String) -> std::result::Result<Arc<Self>, BindError> {
        let manifest = ModelManifest::bundled().map_err(map_error)?;
        let store = ModelStore::new(root);
        let id = ModelId::try_from(model_id).map_err(|_| BindError::ModelNotInstalled)?;
        let entry = store
            .entry(&manifest, &id)
            .ok_or(BindError::ModelNotInstalled)?;
        Self::open(&store, &entry)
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

impl Engine {
    fn open(store: &ModelStore, entry: &ModelEntry) -> std::result::Result<Arc<Self>, BindError> {
        let threads = engine_threads();
        let transcriber: Box<dyn Transcriber> = match entry.engine() {
            EngineSpec::TinyAsr { .. } => {
                Box::new(TinyAsrTranscriber::load(store, entry, threads).map_err(map_error)?)
            }
            // It refuses a voice.
            _ => Box::new(SherpaTranscriber::load(store, entry, threads).map_err(map_error)?),
        };
        Ok(Arc::new(Self {
            model_id: entry.id().to_string(),
            session: Mutex::new(Session::new(transcriber)),
        }))
    }
}

/// One loaded voice. `synthesize_sentence_pcm16` blocks; call it from a worker thread.
#[derive(uniffi::Object)]
pub struct TtsEngine {
    model_id: String,
    sample_rate: u32,
    num_speakers: u32,
    synthesizer: Mutex<SherpaTts>,
}

#[uniffi::export]
impl TtsEngine {
    #[uniffi::constructor]
    pub fn load(root: String) -> std::result::Result<Arc<Self>, BindError> {
        let manifest = ModelManifest::bundled().map_err(map_error)?;
        let store = ModelStore::new(root);
        let entry = store
            .active_for(&manifest, ModelKind::Tts)
            .ok_or(BindError::NoActiveModel)?;
        Self::open(&store, &entry)
    }

    /// Any installed voice, active or not.
    #[uniffi::constructor]
    pub fn load_model(root: String, model_id: String) -> std::result::Result<Arc<Self>, BindError> {
        let manifest = ModelManifest::bundled().map_err(map_error)?;
        let store = ModelStore::new(root);
        let id = ModelId::try_from(model_id).map_err(|_| BindError::ModelNotInstalled)?;
        let entry = store
            .entry(&manifest, &id)
            .ok_or(BindError::ModelNotInstalled)?;
        Self::open(&store, &entry)
    }

    pub fn model_id(&self) -> String {
        self.model_id.clone()
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn num_speakers(&self) -> u32 {
        self.num_speakers
    }

    /// Little-endian mono PCM16 at `sample_rate`.
    pub fn synthesize_sentence_pcm16(
        &self,
        text: String,
        speed: f32,
        sid: i32,
    ) -> std::result::Result<Vec<u8>, BindError> {
        let synthesizer = self.synthesizer.lock().map_err(|_| BindError::Failed {
            detail: "synthesizer unavailable".into(),
        })?;
        let samples = synthesizer
            .synthesize(&text, speed, sid)
            .map_err(map_error)?;
        Ok(f32_to_pcm16_le(&samples))
    }
}

impl TtsEngine {
    fn open(store: &ModelStore, entry: &ModelEntry) -> std::result::Result<Arc<Self>, BindError> {
        let synthesizer = SherpaTts::load(store, entry, engine_threads()).map_err(map_error)?;
        Ok(Arc::new(Self {
            model_id: entry.id().to_string(),
            sample_rate: synthesizer.sample_rate(),
            num_speakers: synthesizer.num_speakers(),
            synthesizer: Mutex::new(synthesizer),
        }))
    }
}

fn engine_threads() -> NonZeroU8 {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
    NonZeroU8::new(u8::try_from(threads).unwrap_or(1)).unwrap_or(NonZeroU8::MIN)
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
    fn engine_load_model_needs_an_installed_model_and_a_safe_id() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        for id in ["moonshine-tiny-en-v2", "../x", ""] {
            assert!(matches!(
                Engine::load_model(path.clone(), id.into()),
                Err(BindError::ModelNotInstalled)
            ));
        }
    }

    /// Installs `id` with a one-file saved entry, so no real model has to be on disk.
    fn install(root: &Path, id: &str, extra: serde_json::Value) {
        let dir = root.join("models").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.bin"), b"data").unwrap();
        let mut entry = serde_json::json!({
            "id": id, "tier": "lite", "languages": ["en"], "license": "test", "attribution": "test",
            "recommend_min_ram_bytes": null,
            "engine": {"type":"nemo-ctc", "model":"model.bin", "tokens":"model.bin"},
            "files": [{"name":"model.bin", "url":"https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/model.bin", "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":4}]
        });
        if let (Some(entry), Some(extra)) = (entry.as_object_mut(), extra.as_object()) {
            entry.extend(extra.clone());
        }
        std::fs::write(dir.join(wispr_core::store::ENTRY_FILE), entry.to_string()).unwrap();
    }

    #[test]
    fn installed_models_lists_downloaded_ones_with_name_icon_time_and_active() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        assert!(installed_models(path.clone()).is_empty());
        install(root.path(), "moonshine-tiny-en-v2", serde_json::json!({}));
        install(
            root.path(),
            "dropped-model",
            serde_json::json!({"status": "testing"}),
        );
        wispr_core::compare::record(
            root.path(),
            &[wispr_core::compare::Measurement {
                id: "moonshine-tiny-en-v2".into(),
                load_ms: 100,
                transcribe_ms: 900,
                peak_bytes: None,
                audio_ms: 3000,
                date: 0,
            }],
            &[],
        )
        .unwrap();
        activate_model(path.clone(), "dropped-model".into()).unwrap();
        assert_eq!(active_model(path.clone()).as_deref(), Some("dropped-model"));
        activate_model(path.clone(), "moonshine-tiny-en-v2".into()).unwrap();
        assert_eq!(
            active_model(path.clone()).as_deref(),
            Some("moonshine-tiny-en-v2")
        );
        assert_eq!(
            installed_models(path),
            [
                InstalledModel {
                    id: "moonshine-tiny-en-v2".into(),
                    name: "Light".into(),
                    icon: Some("moon".into()),
                    testing: false,
                    measured_ms: Some(900),
                    active: true,
                },
                InstalledModel {
                    id: "dropped-model".into(),
                    name: "dropped-model".into(),
                    icon: None,
                    testing: true,
                    measured_ms: None,
                    active: false,
                },
            ]
        );
    }

    #[test]
    fn installed_models_leaves_out_voices_that_dictation_cannot_use() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        install(root.path(), "moonshine-tiny-en-v2", serde_json::json!({}));
        install(
            root.path(),
            "a-voice",
            serde_json::json!({"engine": {
                "type": "kokoro", "model": "model.bin", "voices": "model.bin",
                "tokens": "model.bin", "lexicon": "model.bin"
            }}),
        );
        let store = ModelStore::new(root.path());
        assert_eq!(
            store
                .installed_for(&ModelManifest::bundled().unwrap(), ModelKind::Tts)
                .len(),
            1,
            "the voice itself is installed"
        );
        let ids: Vec<String> = installed_models(path).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["moonshine-tiny-en-v2"]);
    }

    fn a_voice() -> serde_json::Value {
        serde_json::json!({"engine": {
            "type": "kokoro", "model": "model.bin", "voices": "model.bin",
            "tokens": "model.bin", "lexicon": "model.bin"
        }})
    }

    #[test]
    fn installed_models_never_borrow_a_name_or_icon_from_the_other_kind() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        // Each id is bundled, but for the other kind than the installed model.
        install(root.path(), "supertonic-tts-int8", serde_json::json!({}));
        install(root.path(), "moonshine-tiny-en-v2", a_voice());
        let stt = installed_models(path.clone());
        assert_eq!(stt.len(), 1);
        assert_eq!(stt[0].name, "supertonic-tts-int8");
        assert_eq!(stt[0].icon, None);
        let tts = installed_tts_models(path);
        assert_eq!(tts.len(), 1);
        assert_eq!(tts[0].name, "moonshine-tiny-en-v2");
        assert_eq!(tts[0].icon, None);
    }

    #[test]
    fn voices_and_speech_models_are_listed_and_active_separately() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        assert!(installed_tts_models(path.clone()).is_empty());
        assert_eq!(active_tts_model(path.clone()), None);
        install(root.path(), "moonshine-tiny-en-v2", serde_json::json!({}));
        install(root.path(), "supertonic-tts-int8", a_voice());
        install(root.path(), "b-voice", a_voice());
        activate_model(path.clone(), "moonshine-tiny-en-v2".into()).unwrap();
        activate_tts_model(path.clone(), "supertonic-tts-int8".into()).unwrap();
        // Each kind has its own results; a stray number must not reach the other.
        wispr_core::compare::record(
            root.path(),
            &[wispr_core::compare::Measurement {
                id: "supertonic-tts-int8".into(),
                load_ms: 1,
                transcribe_ms: 2,
                peak_bytes: None,
                audio_ms: 3,
                date: 0,
            }],
            &[],
        )
        .unwrap();
        wispr_core::tts_compare::record(
            root.path(),
            &["b-voice", "moonshine-tiny-en-v2"].map(|id| {
                wispr_core::tts_compare::TtsMeasurement {
                    id: id.into(),
                    load_ms: 1,
                    ttfa_ms: 2,
                    synth_ms: 1_200,
                    audio_ms: 15_000,
                    peak_bytes: None,
                    date: 0,
                }
            }),
            &[],
        )
        .unwrap();
        let tts: Vec<_> = installed_tts_models(path.clone())
            .into_iter()
            .map(|m| (m.id, m.name, m.measured_ms, m.active))
            .collect();
        assert_eq!(
            tts,
            [
                (
                    "supertonic-tts-int8".to_owned(),
                    "Supertonic".to_owned(),
                    None,
                    true
                ),
                (
                    "b-voice".to_owned(),
                    "b-voice".to_owned(),
                    Some(1_200),
                    false
                ),
            ]
        );
        let stt: Vec<_> = installed_models(path.clone())
            .into_iter()
            .map(|m| (m.id, m.measured_ms, m.active))
            .collect();
        assert_eq!(stt, [("moonshine-tiny-en-v2".to_owned(), None, true)]);
        assert_eq!(
            active_tts_model(path.clone()).as_deref(),
            Some("supertonic-tts-int8")
        );
        assert_eq!(active_model(path).as_deref(), Some("moonshine-tiny-en-v2"));
    }

    #[test]
    fn a_downloaded_voice_lists_its_speakers_and_anything_else_none() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        install(root.path(), "moonshine-tiny-en-v2", serde_json::json!({}));
        install(root.path(), "a-voice", a_voice());
        // ModelProto.metadata_props with one entry: speaker_names = "af_sky,x".
        let model = b"\x72\x19\x0a\x0dspeaker_names\x12\x08af_sky,x";
        let entry = root
            .path()
            .join("models/a-voice")
            .join(wispr_core::store::ENTRY_FILE);
        let sized = std::fs::read_to_string(&entry)
            .unwrap()
            .replace("\"size_bytes\":4", "\"size_bytes\":27");
        std::fs::write(entry, sized).unwrap();
        std::fs::write(root.path().join("models/a-voice/model.bin"), model).unwrap();
        assert_eq!(
            tts_model_speakers(path.clone(), "a-voice".into()),
            [
                TtsSpeaker {
                    id: 0,
                    name: "Sky".into(),
                    detail: Some("US F".into()),
                    language: Some("en".into()),
                },
                TtsSpeaker {
                    id: 1,
                    name: "Voice 2".into(),
                    detail: None,
                    language: None,
                },
            ]
        );
        for id in [
            "moonshine-tiny-en-v2",
            "kokoro-int8-en-v1-0",
            "no-such-voice",
            "../a-voice",
            "",
        ] {
            assert_eq!(tts_model_speakers(path.clone(), id.into()), [], "{id}");
        }
    }

    #[test]
    fn neither_kind_can_be_activated_or_loaded_as_the_other() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        install(root.path(), "moonshine-tiny-en-v2", serde_json::json!({}));
        install(root.path(), "a-voice", a_voice());
        assert!(activate_tts_model(path.clone(), "moonshine-tiny-en-v2".into()).is_err());
        assert!(activate_model(path.clone(), "a-voice".into()).is_err());
        for id in ["no-such-voice", "kokoro-int8-en-v1-0", "../x", ""] {
            assert!(activate_tts_model(path.clone(), id.into()).is_err(), "{id}");
            assert!(matches!(
                TtsEngine::load_model(path.clone(), id.into()),
                Err(BindError::ModelNotInstalled)
            ));
        }
        assert!(!root.path().join("active-tts-model.json").exists());
        assert!(!root.path().join("active-model.json").exists());
        assert!(matches!(
            TtsEngine::load(path.clone()),
            Err(BindError::NoActiveModel)
        ));
        assert!(matches!(
            TtsEngine::load_model(path, "moonshine-tiny-en-v2".into()),
            Err(BindError::Failed { .. })
        ));
    }

    #[test]
    fn tts_sentences_are_cleaned_and_split() {
        assert_eq!(
            prepare_tts_sentences("# Merged #131\n\nAll the **tests** pass now.".into(), true),
            [
                "Merged number one hundred thirty one.",
                "All the tests pass now."
            ]
        );
        assert!(prepare_tts_sentences(" \n ".into(), true).is_empty());
        assert!(
            prepare_tts_sentences("All the **tests** pass now.".into(), false)[0].contains("**")
        );
    }

    #[test]
    fn tts_settings_round_trip_and_refuse_bad_values() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        let defaults = tts_settings(path.clone());
        assert_eq!(
            defaults,
            TtsSettings {
                speed: 1.0,
                clean_markdown: true,
                speakers: HashMap::new()
            }
        );
        let changed = TtsSettings {
            speed: 1.5,
            clean_markdown: false,
            speakers: HashMap::from([("supertonic-tts-int8".to_owned(), 3)]),
        };
        let patch = TtsSettingsPatch {
            speed: Some(1.5),
            clean_markdown: Some(false),
            speaker: Some(SpeakerChoice {
                model_id: "supertonic-tts-int8".to_owned(),
                speaker: 3,
            }),
        };
        assert_eq!(update_tts_settings(path.clone(), patch).unwrap(), changed);
        assert_eq!(tts_settings(path.clone()), changed);
        for speed in [f32::NAN, 0.0, 99.0] {
            let bad = TtsSettingsPatch {
                speed: Some(speed),
                ..Default::default()
            };
            assert!(update_tts_settings(path.clone(), bad).is_err());
        }
        assert_eq!(tts_settings(path), changed);
    }

    /// Needs a real voice: `WISPR_TTS_ROOT=<models root> cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a downloaded voice"]
    fn a_real_voice_speaks_pcm16() {
        let root = std::env::var("WISPR_TTS_ROOT").unwrap();
        let engine = TtsEngine::load(root).unwrap();
        assert!(engine.num_speakers() >= 1);
        let pcm = engine
            .synthesize_sentence_pcm16("The tests pass.".into(), 1.0, 0)
            .unwrap();
        assert_eq!(pcm.len() % 2, 0);
        assert!(pcm.len() > engine.sample_rate() as usize / 2);
        assert!(pcm.iter().any(|byte| *byte != 0));
    }

    #[test]
    fn activate_model_refuses_unknown_missing_and_unsafe_ids() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        for id in [
            "moonshine-tiny-en-v2",
            "no-such-model",
            "../x",
            "",
            "a/../b",
        ] {
            assert!(activate_model(path.clone(), id.into()).is_err(), "{id}");
        }
        assert!(!root.path().join("active-model.json").exists());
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

    #[test]
    fn profiles_export_returns_defaults_and_saved_changes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        let defaults = profiles(path.clone());
        assert!(!defaults.enabled);
        assert_eq!(defaults.provider, AiProvider::OpenRouter);
        assert_eq!(defaults.active, "office");
        assert_eq!(defaults.profiles.len(), 3);
        assert_eq!(defaults.profiles[2].name, "Vibe coding");
        assert_eq!(defaults.profiles[0].name, "Office");
        assert_eq!(defaults.profiles[1].guardrails, "Casual, warm, short");

        let store = ProfileStore::new(root.path());
        store
            .save_profile(None, "Friends", "Warm", Some("model/a"), None)
            .unwrap();
        store.set_enabled(true).unwrap();
        store
            .set_provider(core_rewrite::Provider::OpenCodeGo)
            .unwrap();
        let saved = profiles(path);
        assert!(saved.enabled);
        assert_eq!(saved.provider, AiProvider::OpenCodeGo);
        assert_eq!(saved.profiles.len(), 4);
        assert_eq!(saved.profiles[3].id, "profile-4");
        assert_eq!(saved.profiles[3].model.as_deref(), Some("model/a"));
        assert_eq!(saved.profiles[3].color, "#ff5f6d");
    }

    #[test]
    fn profiles_export_always_carries_a_display_colour() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        std::fs::write(
            ProfileStore::new(root.path()).path(),
            r#"{"version":2,"enabled":true,"provider":"openrouter","active":"a","profiles":[{"id":"a","name":"A","guardrails":"","model":null},{"id":"b","name":"B","guardrails":"","model":null}]}"#,
        )
        .unwrap();
        let colours: Vec<String> = profiles(path)
            .profiles
            .into_iter()
            .map(|profile| profile.color)
            .collect();
        assert_eq!(colours, vec!["#6a48ff", "#53e0a4"]);
    }

    #[test]
    fn active_profile_export_selects_an_existing_profile() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        let selected = set_active_profile(path.clone(), "friendly".into()).unwrap();
        assert_eq!(selected.active, "friendly");
        assert_eq!(profiles(path).active, "friendly");
    }

    #[test]
    fn rewrite_checks_off_key_and_empty_speech_before_any_network() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_string_lossy().into_owned();
        let error = rewrite(
            path.clone(),
            "sk-test-key".into(),
            RewriteMode::Generate,
            "hello".into(),
            String::new(),
        )
        .expect_err("AI is off by default");
        assert!(matches!(&error, BindError::Disabled));
        assert!(!error.to_string().contains("sk-test-key"));

        ProfileStore::new(root.path()).set_enabled(true).unwrap();
        let error = rewrite(
            path.clone(),
            "   ".into(),
            RewriteMode::Generate,
            "hello".into(),
            String::new(),
        )
        .expect_err("no key");
        assert!(matches!(&error, BindError::NoKey));

        let error = rewrite(
            path,
            "sk-test-key".into(),
            RewriteMode::Polish,
            "  ".into(),
            "field text".into(),
        )
        .expect_err("empty speech");
        assert!(matches!(&error, BindError::Empty));
        assert!(!error.to_string().contains("sk-test-key"));
    }

    #[test]
    fn rewrite_errors_map_to_plain_bind_kinds() {
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::Disabled),
            BindError::Disabled
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::NoKey),
            BindError::NoKey
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::BadKey),
            BindError::BadKey
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::Offline),
            BindError::Offline
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::Timeout),
            BindError::Timeout
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::Provider(429)),
            BindError::Provider { status } if status == 429
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::Empty),
            BindError::Empty
        ));
        assert!(matches!(
            map_rewrite_error(core_rewrite::RewriteError::TooLarge { limit: 64 }),
            BindError::TooLarge
        ));
    }

    #[test]
    fn provider_and_mode_wrappers_convert_both_ways() {
        for (provider, core) in [
            (AiProvider::OpenRouter, core_rewrite::Provider::OpenRouter),
            (AiProvider::OpenCodeGo, core_rewrite::Provider::OpenCodeGo),
        ] {
            assert_eq!(core_rewrite::Provider::from(provider), core);
            assert_eq!(AiProvider::from(core), provider);
        }
        for (mode, core) in [
            (RewriteMode::Generate, core_rewrite::Mode::Generate),
            (RewriteMode::Polish, core_rewrite::Mode::Polish),
        ] {
            assert_eq!(core_rewrite::Mode::from(mode), core);
        }
    }
}

uniffi::setup_scaffolding!();
