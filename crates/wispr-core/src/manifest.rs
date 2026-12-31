use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    High,
    Standard,
    Lite,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct ModelId(String);

impl ModelId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for ModelId {
    type Error = CoreError;
    fn try_from(value: String) -> Result<Self> {
        if value.is_empty()
            || value.len() > 64
            || !value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(invalid("id", "must match [a-z0-9-]{1,64}"));
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Stt,
    Tts,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Engine {
    NemoTransducer {
        encoder: SafeFileName,
        decoder: SafeFileName,
        joiner: SafeFileName,
        tokens: SafeFileName,
    },
    MoonshineV2 {
        encoder: SafeFileName,
        merged_decoder: SafeFileName,
        tokens: SafeFileName,
    },
    NemoCtc {
        model: SafeFileName,
        tokens: SafeFileName,
    },
    OmnilingualCtc {
        model: SafeFileName,
        tokens: SafeFileName,
    },
    Whisper {
        encoder: SafeFileName,
        decoder: SafeFileName,
        tokens: SafeFileName,
    },
    Supertonic {
        duration_predictor: SafeFileName,
        text_encoder: SafeFileName,
        vector_estimator: SafeFileName,
        vocoder: SafeFileName,
        tts_json: SafeFileName,
        unicode_indexer: SafeFileName,
        voice_style: SafeFileName,
    },
    Kokoro {
        model: SafeFileName,
        voices: SafeFileName,
        tokens: SafeFileName,
        lexicon: SafeFileName,
    },
    /// Telegram's TinyASR. Without `lid` the recognizer tries each language itself.
    TinyAsr {
        model: SafeFileName,
        vad: SafeFileName,
        #[serde(skip_serializing_if = "Option::is_none")]
        lid: Option<SafeFileName>,
    },
}

impl Engine {
    /// Whether this engine transcribes speech (STT) or synthesizes it (TTS).
    pub fn kind(&self) -> ModelKind {
        match self {
            Self::NemoTransducer { .. }
            | Self::MoonshineV2 { .. }
            | Self::NemoCtc { .. }
            | Self::OmnilingualCtc { .. }
            | Self::Whisper { .. }
            | Self::TinyAsr { .. } => ModelKind::Stt,
            Self::Supertonic { .. } | Self::Kokoro { .. } => ModelKind::Tts,
        }
    }
}

/// `Testing` models are offered but never recommended; the maintainer still judges them on a phone.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Stable,
    Testing,
}

/// Our own drawings of a model's logo; a list can only pick one by name, never send an image.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Icon {
    Bird,
    Moon,
    Deva,
    Tamil,
    Globe,
}

impl Icon {
    /// The name `models.json` uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bird => "bird",
            Self::Moon => "moon",
            Self::Deva => "deva",
            Self::Tamil => "tamil",
            Self::Globe => "globe",
        }
    }
}

const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct SafeFileName(String);
impl SafeFileName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for SafeFileName {
    type Error = CoreError;
    fn try_from(value: String) -> Result<Self> {
        let valid = !value.is_empty()
            && value.len() <= 128
            && !value.starts_with('.')
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !valid {
            return Err(invalid("name", "must be 1..=128 ASCII letters, digits, dot, underscore or hyphen and must not start with dot"));
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PinnedUrl(String);
impl PinnedUrl {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for PinnedUrl {
    type Error = CoreError;
    fn try_from(value: String) -> Result<Self> {
        // '%' and empty or dot segments are refused so nothing can normalise away the commit.
        let pinned = value
            .strip_prefix("https://huggingface.co/")
            .is_some_and(|path| {
                let segments: Vec<&str> = path.split('/').collect();
                let plain = segments.iter().all(|segment| {
                    !matches!(*segment, "" | "." | "..")
                        && segment
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                });
                plain
                    && segments.windows(3).any(|window| {
                        window[0] == "resolve" && window[1].len() == 40 && is_lower_hex(window[1])
                    })
            });
        if !pinned {
            return Err(invalid(
                "url",
                "must be an https huggingface.co URL pinned to a 40-character lowercase commit",
            ));
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Sha256Hex(String);
impl Sha256Hex {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for Sha256Hex {
    type Error = CoreError;
    fn try_from(value: String) -> Result<Self> {
        if value.len() != 64 || !is_lower_hex(&value) {
            return Err(invalid(
                "sha256",
                "must be 64 lowercase hexadecimal characters",
            ));
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ModelFile {
    name: SafeFileName,
    url: PinnedUrl,
    sha256: Sha256Hex,
    size_bytes: u64,
}
impl ModelFile {
    pub fn name(&self) -> &SafeFileName {
        &self.name
    }
    pub fn url(&self) -> &PinnedUrl {
        &self.url
    }
    pub fn sha256(&self) -> &Sha256Hex {
        &self.sha256
    }
    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ModelEntry {
    id: ModelId,
    tier: Tier,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<Icon>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    languages: Vec<String>,
    license: String,
    attribution: String,
    recommend_min_ram_bytes: Option<u64>,
    engine: Engine,
    files: Vec<ModelFile>,
}
impl ModelEntry {
    fn is_recommendable(&self) -> bool {
        self.status == Status::Stable && self.recommend_min_ram_bytes.is_some()
    }
    pub fn id(&self) -> &ModelId {
        &self.id
    }
    pub(crate) fn with_id(self, id: ModelId) -> Self {
        Self { id, ..self }
    }
    pub fn tier(&self) -> Tier {
        self.tier
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn icon(&self) -> Option<Icon> {
        self.icon
    }
    /// The display name the list gives, trimmed; the app's own words win over it.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    pub fn languages(&self) -> &[String] {
        &self.languages
    }
    pub fn license(&self) -> &str {
        &self.license
    }
    pub fn attribution(&self) -> &str {
        &self.attribution
    }
    pub fn recommend_min_ram_bytes(&self) -> Option<u64> {
        self.recommend_min_ram_bytes
    }
    pub fn engine(&self) -> &Engine {
        &self.engine
    }
    pub fn kind(&self) -> ModelKind {
        self.engine.kind()
    }
    pub fn files(&self) -> &[ModelFile] {
        &self.files
    }
    /// One entry on its own, checked like an entry of the list. The store saves one next to
    /// each model's files, so the model keeps working when a newer list no longer has it.
    pub fn parse(json: &str) -> Result<Self> {
        if json.len() > MAX_MANIFEST_BYTES {
            return Err(invalid("entry", "exceeds 1 MiB"));
        }
        let raw: RawEntry = serde_json::from_str(json).map_err(manifest_error)?;
        validate_entry(raw)
    }
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| invalid("entry", &e.to_string()))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ModelManifest {
    version: u32,
    /// Raised on every change to the list; a fetched list is used only when it is higher.
    revision: u32,
    models: Vec<ModelEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recommendation_evidence: Option<String>,
}
impl ModelManifest {
    pub fn bundled() -> Result<Self> {
        Self::parse(include_str!("../assets/models.json"))
    }

    pub fn parse(json: &str) -> Result<Self> {
        if json.len() > MAX_MANIFEST_BYTES {
            return Err(invalid("manifest", "exceeds 1 MiB"));
        }
        let raw: RawManifest = serde_json::from_str(json).map_err(manifest_error)?;
        Self::try_from(raw)
    }

    /// For a list fetched from the network: the same checks as `parse`, except that an entry
    /// whose engine type this app doesn't know is left out instead of failing the whole list,
    /// and an icon this app doesn't draw counts as none.
    pub fn parse_fetched(json: &str) -> Result<Self> {
        if json.len() > MAX_MANIFEST_BYTES {
            return Err(invalid("manifest", "exceeds 1 MiB"));
        }
        let mut value: serde_json::Value = serde_json::from_str(json).map_err(manifest_error)?;
        if let Some(models) = value
            .get_mut("models")
            .and_then(serde_json::Value::as_array_mut)
        {
            models.retain(|model| !has_unknown_engine(model));
            for model in models
                .iter_mut()
                .filter_map(serde_json::Value::as_object_mut)
            {
                if model
                    .get("icon")
                    .is_some_and(|icon| serde_json::from_value::<Icon>(icon.clone()).is_err())
                {
                    model.remove("icon");
                }
            }
        }
        let raw: RawManifest = serde_json::from_value(value).map_err(manifest_error)?;
        Self::try_from(raw)
    }
    pub fn version(&self) -> u32 {
        self.version
    }
    pub fn revision(&self) -> u32 {
        self.revision
    }
    pub fn models(&self) -> &[ModelEntry] {
        &self.models
    }
    /// The same list with only the models that `keep` accepts.
    pub fn filtered(mut self, keep: impl FnMut(&ModelEntry) -> bool) -> Self {
        self.models.retain(keep);
        self
    }
    pub fn recommendation_evidence(&self) -> Option<&str> {
        self.recommendation_evidence.as_deref()
    }
    /// The best STT model for a device with this much memory.
    pub fn recommend(&self, total_ram_bytes: u64) -> Option<&ModelEntry> {
        self.recommend_for(ModelKind::Stt, total_ram_bytes)
    }

    /// The best model of `kind` for a device with this much memory: the highest threshold that
    /// fits, or the lowest one when none does. `Testing` models are never picked.
    pub fn recommend_for(&self, kind: ModelKind, total_ram_bytes: u64) -> Option<&ModelEntry> {
        let candidates = || {
            self.models
                .iter()
                .filter(|model| model.kind() == kind && model.is_recommendable())
        };
        candidates()
            .filter(|model| model.recommend_min_ram_bytes <= Some(total_ram_bytes))
            .max_by_key(|model| model.recommend_min_ram_bytes)
            .or_else(|| candidates().min_by_key(|model| model.recommend_min_ram_bytes))
    }
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| invalid("manifest", &e.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    version: u32,
    #[serde(default)]
    revision: u32,
    models: Vec<RawEntry>,
    recommendation_evidence: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    id: String,
    tier: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    name: Option<String>,
    languages: Vec<String>,
    license: String,
    attribution: String,
    /// `null` means "never recommended". With `deserialize_with` the field can't be left out.
    #[serde(deserialize_with = "Option::deserialize")]
    recommend_min_ram_bytes: Option<u64>,
    engine: RawEngine,
    files: Vec<RawFile>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum RawEngine {
    NemoTransducer {
        encoder: String,
        decoder: String,
        joiner: String,
        tokens: String,
    },
    MoonshineV2 {
        encoder: String,
        merged_decoder: String,
        tokens: String,
    },
    NemoCtc {
        model: String,
        tokens: String,
    },
    OmnilingualCtc {
        model: String,
        tokens: String,
    },
    Whisper {
        encoder: String,
        decoder: String,
        tokens: String,
    },
    Supertonic {
        duration_predictor: String,
        text_encoder: String,
        vector_estimator: String,
        vocoder: String,
        tts_json: String,
        unicode_indexer: String,
        voice_style: String,
    },
    Kokoro {
        model: String,
        voices: String,
        tokens: String,
        lexicon: String,
    },
    TinyAsr {
        model: String,
        vad: String,
        #[serde(default)]
        lid: Option<String>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    name: String,
    url: String,
    sha256: String,
    size_bytes: u64,
}

impl TryFrom<RawManifest> for ModelManifest {
    type Error = CoreError;
    fn try_from(raw: RawManifest) -> Result<Self> {
        if raw.version != 1 {
            return Err(invalid("version", "only version 1 is supported"));
        }
        if raw
            .recommendation_evidence
            .as_ref()
            .is_some_and(|evidence| evidence.trim().is_empty())
        {
            return Err(invalid("recommendation_evidence", "must not be empty"));
        }
        let mut ids = HashSet::new();
        let models = raw
            .models
            .into_iter()
            .map(|entry| {
                let entry = validate_entry(entry)?;
                if !ids.insert(entry.id.clone()) {
                    return Err(invalid("id", "duplicate model id"));
                }
                Ok(entry)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut thresholds = HashSet::new();
        let mut has_stt_threshold = false;
        for model in models.iter().filter(|model| model.is_recommendable()) {
            let Some(threshold) = model.recommend_min_ram_bytes else {
                continue;
            };
            if !thresholds.insert((model.kind(), threshold)) {
                return Err(invalid(
                    "recommend_min_ram_bytes",
                    "thresholds must be distinct",
                ));
            }
            if model.kind() == ModelKind::Stt {
                has_stt_threshold = true;
            }
        }
        if !has_stt_threshold {
            return Err(invalid(
                "recommend_min_ram_bytes",
                "at least one stable model must have a threshold",
            ));
        }
        Ok(Self {
            version: raw.version,
            revision: raw.revision,
            models,
            recommendation_evidence: raw.recommendation_evidence,
        })
    }
}

fn validate_entry(entry: RawEntry) -> Result<ModelEntry> {
    let id = ModelId::try_from(entry.id)?;
    let tier = match entry.tier.as_str() {
        "high" => Tier::High,
        "standard" => Tier::Standard,
        "lite" => Tier::Lite,
        _ => return Err(invalid("tier", "must be high, standard or lite")),
    };
    let status = match entry.status.as_deref() {
        None | Some("stable") => Status::Stable,
        Some("testing") => Status::Testing,
        Some(_) => return Err(invalid("status", "must be stable or testing")),
    };
    let icon = entry
        .icon
        .map(|icon| {
            serde_json::from_value::<Icon>(serde_json::Value::String(icon))
                .map_err(|_| invalid("icon", "must be bird, moon, deva, tamil or globe"))
        })
        .transpose()?;
    let name = entry
        .name
        .map(|name| {
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME_CHARS {
                return Err(invalid("name", "must be 1..=40 characters"));
            }
            Ok(trimmed.to_owned())
        })
        .transpose()?;
    if entry.languages.is_empty()
        || entry
            .languages
            .iter()
            .any(|language| !valid_language_tag(language))
    {
        return Err(invalid(
            "languages",
            "must contain non-empty BCP-47 language tags",
        ));
    }
    if entry.license.trim().is_empty() {
        return Err(invalid("license", "must not be empty"));
    }
    if entry.attribution.trim().is_empty() {
        return Err(invalid("attribution", "must not be empty"));
    }
    if entry.files.is_empty() {
        return Err(invalid("files", "must not be empty"));
    }
    let mut names = HashSet::new();
    let mut total = 0u64;
    let files = entry
        .files
        .into_iter()
        .map(|file| {
            let name = SafeFileName::try_from(file.name)?;
            if !names.insert(name.as_str().to_owned()) {
                return Err(invalid("files.name", "duplicate file name"));
            }
            let url = PinnedUrl::try_from(file.url)?;
            let sha256 = Sha256Hex::try_from(file.sha256)?;
            if file.size_bytes == 0 || file.size_bytes > MAX_FILE_BYTES {
                return Err(invalid("size_bytes", "must be between 1 byte and 2 GiB"));
            }
            total = total
                .checked_add(file.size_bytes)
                .ok_or_else(|| invalid("size_bytes", "total size overflow"))?;
            if total > MAX_FILE_BYTES {
                return Err(invalid("size_bytes", "entry total exceeds 2 GiB"));
            }
            Ok(ModelFile {
                name,
                url,
                sha256,
                size_bytes: file.size_bytes,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let engine = match entry.engine {
        RawEngine::NemoTransducer {
            encoder,
            decoder,
            joiner,
            tokens,
        } => Engine::NemoTransducer {
            encoder: SafeFileName::try_from(encoder)?,
            decoder: SafeFileName::try_from(decoder)?,
            joiner: SafeFileName::try_from(joiner)?,
            tokens: SafeFileName::try_from(tokens)?,
        },
        RawEngine::MoonshineV2 {
            encoder,
            merged_decoder,
            tokens,
        } => Engine::MoonshineV2 {
            encoder: SafeFileName::try_from(encoder)?,
            merged_decoder: SafeFileName::try_from(merged_decoder)?,
            tokens: SafeFileName::try_from(tokens)?,
        },
        RawEngine::NemoCtc { model, tokens } => Engine::NemoCtc {
            model: SafeFileName::try_from(model)?,
            tokens: SafeFileName::try_from(tokens)?,
        },
        RawEngine::OmnilingualCtc { model, tokens } => Engine::OmnilingualCtc {
            model: SafeFileName::try_from(model)?,
            tokens: SafeFileName::try_from(tokens)?,
        },
        RawEngine::Whisper {
            encoder,
            decoder,
            tokens,
        } => Engine::Whisper {
            encoder: SafeFileName::try_from(encoder)?,
            decoder: SafeFileName::try_from(decoder)?,
            tokens: SafeFileName::try_from(tokens)?,
        },
        RawEngine::Supertonic {
            duration_predictor,
            text_encoder,
            vector_estimator,
            vocoder,
            tts_json,
            unicode_indexer,
            voice_style,
        } => Engine::Supertonic {
            duration_predictor: SafeFileName::try_from(duration_predictor)?,
            text_encoder: SafeFileName::try_from(text_encoder)?,
            vector_estimator: SafeFileName::try_from(vector_estimator)?,
            vocoder: SafeFileName::try_from(vocoder)?,
            tts_json: SafeFileName::try_from(tts_json)?,
            unicode_indexer: SafeFileName::try_from(unicode_indexer)?,
            voice_style: SafeFileName::try_from(voice_style)?,
        },
        RawEngine::Kokoro {
            model,
            voices,
            tokens,
            lexicon,
        } => Engine::Kokoro {
            model: SafeFileName::try_from(model)?,
            voices: SafeFileName::try_from(voices)?,
            tokens: SafeFileName::try_from(tokens)?,
            lexicon: SafeFileName::try_from(lexicon)?,
        },
        RawEngine::TinyAsr { model, vad, lid } => Engine::TinyAsr {
            model: SafeFileName::try_from(model)?,
            vad: SafeFileName::try_from(vad)?,
            lid: lid.map(SafeFileName::try_from).transpose()?,
        },
    };
    let roles: Vec<&SafeFileName> = match &engine {
        Engine::NemoTransducer {
            encoder,
            decoder,
            joiner,
            tokens,
        } => vec![encoder, decoder, joiner, tokens],
        Engine::MoonshineV2 {
            encoder,
            merged_decoder: decoder,
            tokens,
        }
        | Engine::Whisper {
            encoder,
            decoder,
            tokens,
        } => vec![encoder, decoder, tokens],
        Engine::NemoCtc { model, tokens } | Engine::OmnilingualCtc { model, tokens } => {
            vec![model, tokens]
        }
        Engine::Supertonic {
            duration_predictor,
            text_encoder,
            vector_estimator,
            vocoder,
            tts_json,
            unicode_indexer,
            voice_style,
        } => vec![
            duration_predictor,
            text_encoder,
            vector_estimator,
            vocoder,
            tts_json,
            unicode_indexer,
            voice_style,
        ],
        Engine::Kokoro {
            model,
            voices,
            tokens,
            lexicon,
        } => vec![model, voices, tokens, lexicon],
        Engine::TinyAsr { model, vad, lid } => [model, vad].into_iter().chain(lid).collect(),
    };
    if roles.iter().any(|role| !names.contains(role.as_str())) {
        return Err(invalid(
            "engine",
            "every engine role must name a file in files",
        ));
    }
    Ok(ModelEntry {
        id,
        tier,
        status,
        icon,
        name,
        languages: entry.languages,
        license: entry.license,
        attribution: entry.attribution,
        recommend_min_ram_bytes: entry.recommend_min_ram_bytes,
        engine,
        files,
    })
}

fn manifest_error(error: serde_json::Error) -> CoreError {
    let message = error.to_string();
    // RawEngine is the only enum parsed here, so an unknown variant is always its tag.
    if message.starts_with("unknown variant") {
        invalid("engine.type", &message)
    } else {
        CoreError::InvalidManifest(message)
    }
}

fn has_unknown_engine(model: &serde_json::Value) -> bool {
    model.get("engine").is_some_and(|engine| {
        serde_json::from_value::<RawEngine>(engine.clone())
            .is_err_and(|error| error.to_string().starts_with("unknown variant"))
    })
}

fn invalid(field: &str, reason: &str) -> CoreError {
    CoreError::InvalidManifest(format!("{field}: {reason}"))
}

pub(crate) fn valid_language_tag(language: &str) -> bool {
    let mut subtags = language.split('-');
    let Some(primary) = subtags.next() else {
        return false;
    };
    (2..=8).contains(&primary.len())
        && primary.bytes().all(|byte| byte.is_ascii_alphabetic())
        && subtags.all(|subtag| {
            (1..=8).contains(&subtag.len())
                && subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

pub(crate) fn is_lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
