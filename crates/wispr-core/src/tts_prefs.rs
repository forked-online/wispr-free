//! Persistent TTS playback preferences (`<root>/tts-settings.json`, #135).
//! Stores only playback speed, markdown-clean toggle, and per-model speaker IDs — never text.

use crate::manifest::ModelId;
use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "tts-settings.json";
const LOCK_FILE: &str = "tts-settings.lock";
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.5;
const MAX_SETTINGS_BYTES: u64 = 16 * 1024;
const MAX_SPEAKER_ENTRIES: usize = 64;

/// Serialized for the app's UI; the file on disk has its own shape, `SettingsFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSettings {
    pub speed: f32,
    pub clean_markdown: bool,
    pub speakers: BTreeMap<String, i32>,
}

impl Default for TtsSettings {
    fn default() -> Self {
        Self {
            speed: 1.0,
            clean_markdown: true,
            speakers: BTreeMap::new(),
        }
    }
}

impl TtsSettings {
    pub fn speaker_for(&self, model_id: &str) -> i32 {
        self.speakers.get(model_id).copied().unwrap_or(0)
    }

    pub fn set_speaker(&mut self, model_id: &str, sid: i32) -> Result<()> {
        validate_speaker_entry(model_id, sid)?;
        if !self.speakers.contains_key(model_id) && self.speakers.len() >= MAX_SPEAKER_ENTRIES {
            return Err(CoreError::InvalidTtsSettings(
                "too many saved speaker preferences".into(),
            ));
        }
        self.speakers.insert(model_id.to_owned(), sid);
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if !self.speed.is_finite() || !(MIN_SPEED..=MAX_SPEED).contains(&self.speed) {
            return Err(CoreError::InvalidTtsSettings(format!(
                "speed must be between {MIN_SPEED} and {MAX_SPEED}"
            )));
        }
        if self.speakers.len() > MAX_SPEAKER_ENTRIES {
            return Err(CoreError::InvalidTtsSettings(
                "too many saved speaker preferences".into(),
            ));
        }
        for (model_id, &sid) in &self.speakers {
            validate_speaker_entry(model_id, sid)?;
        }
        Ok(())
    }
}

fn validate_speaker_entry(model_id: &str, sid: i32) -> Result<()> {
    ModelId::try_from(model_id.to_owned())
        .map_err(|_| CoreError::InvalidTtsSettings("invalid model id".into()))?;
    if sid < 0 {
        return Err(CoreError::InvalidTtsSettings(
            "speaker id must be non-negative".into(),
        ));
    }
    Ok(())
}

/// The settings one tap changes; the others stay as another process may just have saved them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TtsSettingsPatch {
    pub speed: Option<f32>,
    pub clean_markdown: Option<bool>,
    /// A voice's model id and the speaker it reads with.
    pub speaker: Option<(String, i32)>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    version: u32,
    speed: f32,
    clean_markdown: bool,
    speakers: BTreeMap<String, i32>,
}

pub struct TtsSettingsStore {
    path: PathBuf,
}

impl TtsSettingsStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            path: root.into().join(SETTINGS_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A missing, oversized, corrupt, or unknown-version file returns safe defaults. A finite
    /// speed out of range is clamped, so it doesn't cost the user their saved speakers.
    pub fn load(&self) -> TtsSettings {
        let Ok(metadata) = fs::symlink_metadata(&self.path) else {
            return TtsSettings::default();
        };
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > MAX_SETTINGS_BYTES
        {
            return TtsSettings::default();
        }
        let mut json = String::new();
        let Ok(file) = File::open(&self.path) else {
            return TtsSettings::default();
        };
        if file
            .take(MAX_SETTINGS_BYTES + 1)
            .read_to_string(&mut json)
            .is_err()
            || u64::try_from(json.len()).map_or(true, |n| n > MAX_SETTINGS_BYTES)
        {
            return TtsSettings::default();
        }
        let Ok(parsed) = serde_json::from_str::<SettingsFile>(&json) else {
            return TtsSettings::default();
        };
        if parsed.version != 1 {
            return TtsSettings::default();
        }
        let settings = TtsSettings {
            // Infinity stays as it is, for `validate` to refuse.
            speed: if parsed.speed.is_finite() {
                parsed.speed.clamp(MIN_SPEED, MAX_SPEED)
            } else {
                parsed.speed
            },
            clean_markdown: parsed.clean_markdown,
            speakers: parsed.speakers,
        };
        if settings.validate().is_ok() {
            settings
        } else {
            TtsSettings::default()
        }
    }

    /// Changes only what `patch` names. Reads and writes under a lock that all processes of the app
    /// take, so changes made at the same time never undo one another.
    pub fn update(&self, patch: &TtsSettingsPatch) -> Result<TtsSettings> {
        let _lock = self.lock()?;
        let mut settings = self.load();
        if let Some(speed) = patch.speed {
            settings.speed = speed;
        }
        if let Some(clean_markdown) = patch.clean_markdown {
            settings.clean_markdown = clean_markdown;
        }
        if let Some((model_id, speaker)) = &patch.speaker {
            settings.set_speaker(model_id, *speaker)?;
        }
        self.write(&settings)?;
        Ok(settings)
    }

    /// Replaces everything. To change one setting use [`Self::update`].
    pub fn save(&self, settings: &TtsSettings) -> Result<()> {
        let _lock = self.lock()?;
        self.write(settings)
    }

    /// Held until the file is dropped, also by a process that dies. A file of its own, because every
    /// write puts a new file in the place of the settings.
    fn lock(&self) -> Result<File> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_file_name(LOCK_FILE))?;
        while let Err(error) = file.lock() {
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(error.into());
            }
        }
        Ok(file)
    }

    fn write(&self, settings: &TtsSettings) -> Result<()> {
        settings.validate()?;
        let payload = SettingsFile {
            version: 1,
            speed: settings.speed,
            clean_markdown: settings.clean_markdown,
            speakers: settings.speakers.clone(),
        };
        let bytes = serde_json::to_vec(&payload)
            .map_err(|error| CoreError::InvalidTtsSettings(error.to_string()))?;
        crate::install::atomic_write(&self.path, &bytes)
    }
}
