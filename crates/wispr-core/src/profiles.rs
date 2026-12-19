//! AI writing settings: `<root>/profiles.json` (`{"version":2,"enabled":false,
//! "provider":"openrouter","active":"office","profiles":[…]}`). Validation mirrors what
//! the UI shows; an invalid or unreadable file is treated as missing and gives the
//! defaults. A version-1 file gets the Vibe coding preset once, when it is read. Writes
//! replace the file atomically.
use crate::rewrite::Provider;
use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_PROMPT_CHARS: usize = 4000;
pub const MAX_PROFILES: usize = 20;
pub const MAX_MODEL_CHARS: usize = 200;
const MAX_ID_CHARS: usize = 64;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const VERSION: u32 = 2;
/// Files from before the Vibe coding preset existed.
const VERSION_WITHOUT_VIBE_CODING: u32 = 1;
const FILE_NAME: &str = "profiles.json";

/// The profile colours the overlay and the app offer, in order (prototypes/hold-menu.html).
pub const PALETTE: [&str; 8] = [
    "#6a48ff", "#53e0a4", "#ffd23f", "#ff5f6d", "#4cc3ff", "#ff8a3d", "#e05bd6", "#b8c0cc",
];

const OFFICE_GUARDRAILS: &str = "Professional but human. Short sentences. No emojis. Never invent facts, dates or numbers I didn't say. Keep my meaning; fix grammar and word choice. Indian English is fine.";
const FRIENDLY_GUARDRAILS: &str = "Casual, warm, short";
const VIBE_CODING_ID: &str = "vibe-coding";
const VIBE_CODING_GUARDRAILS: &str = "I'm describing a software problem or task out loud for an AI coding agent. Rewrite it as a clear prompt for that agent. Use the correct technical terms for what I describe, but never add facts I didn't say: no invented file names, error messages, versions, numbers or causes. Keep every detail I gave, and keep code names, commands and paths exactly as I said them. Structure: Goal (one line), What happens now, What should happen, Context and constraints, then Open questions for anything I left vague. Plain sentences, no greeting, no filler.";

fn vibe_coding() -> Profile {
    Profile {
        id: VIBE_CODING_ID.into(),
        name: "Vibe coding".into(),
        guardrails: VIBE_CODING_GUARDRAILS.into(),
        model: None,
        color: Some(PALETTE[2].into()),
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub guardrails: String,
    pub model: Option<String>,
    /// One of [`PALETTE`]. Files written before colours existed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl Profile {
    /// The saved colour, or the palette entry for the profile's position in the list.
    pub fn display_color(&self, index: usize) -> &str {
        self.color
            .as_deref()
            .unwrap_or(PALETTE[index % PALETTE.len()])
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AiSettings {
    pub enabled: bool,
    pub provider: Provider,
    pub active: String,
    pub profiles: Vec<Profile>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::OpenRouter,
            active: "office".into(),
            profiles: vec![
                Profile {
                    id: "office".into(),
                    name: "Office".into(),
                    guardrails: OFFICE_GUARDRAILS.into(),
                    model: None,
                    color: Some(PALETTE[0].into()),
                },
                Profile {
                    id: "friendly".into(),
                    name: "Friendly".into(),
                    guardrails: FRIENDLY_GUARDRAILS.into(),
                    model: None,
                    color: Some(PALETTE[1].into()),
                },
                vibe_coding(),
            ],
        }
    }
}

impl AiSettings {
    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|profile| profile.id == self.active)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StoredSettings {
    version: u32,
    enabled: bool,
    provider: Provider,
    active: String,
    profiles: Vec<Profile>,
}

fn invalid(detail: impl Into<String>) -> CoreError {
    CoreError::InvalidProfiles(detail.into())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn normalize_model(model: Option<&str>) -> Result<Option<String>> {
    let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) else {
        return Ok(None);
    };
    if model.chars().count() > MAX_MODEL_CHARS {
        return Err(invalid(format!(
            "model must be at most {MAX_MODEL_CHARS} characters"
        )));
    }
    if model
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(invalid(
            "model must not contain spaces or control characters",
        ));
    }
    Ok(Some(model.to_owned()))
}

fn normalize(settings: &AiSettings) -> Result<AiSettings> {
    if settings.profiles.is_empty() {
        return Err(invalid("keep at least one profile"));
    }
    if settings.profiles.len() > MAX_PROFILES {
        return Err(invalid(format!(
            "at most {MAX_PROFILES} profiles are allowed"
        )));
    }
    let mut ids = HashSet::with_capacity(settings.profiles.len());
    let mut profiles = Vec::with_capacity(settings.profiles.len());
    for profile in &settings.profiles {
        if !valid_id(&profile.id) {
            return Err(invalid("profile id is invalid"));
        }
        if !ids.insert(profile.id.as_str()) {
            return Err(invalid("profile ids must be unique"));
        }
        let name = profile.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(invalid(format!(
                "profile name must be 1 to {MAX_NAME_CHARS} characters"
            )));
        }
        if name.chars().any(char::is_control) {
            return Err(invalid("profile name must not contain control characters"));
        }
        if profile.guardrails.chars().count() > MAX_PROMPT_CHARS {
            return Err(invalid(format!(
                "guardrails must be at most {MAX_PROMPT_CHARS} characters"
            )));
        }
        if profile
            .guardrails
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
        {
            return Err(invalid(
                "guardrails contain an unsupported control character",
            ));
        }
        if profile
            .color
            .as_deref()
            .is_some_and(|color| !PALETTE.contains(&color))
        {
            return Err(invalid("profile colour is not in the palette"));
        }
        profiles.push(Profile {
            id: profile.id.clone(),
            name: name.to_owned(),
            guardrails: profile.guardrails.clone(),
            model: normalize_model(profile.model.as_deref())?,
            color: profile.color.clone(),
        });
    }
    if !ids.contains(settings.active.as_str()) {
        return Err(invalid("the active profile is not in the list"));
    }
    Ok(AiSettings {
        enabled: settings.enabled,
        provider: settings.provider,
        active: settings.active.clone(),
        profiles,
    })
}

/// Owns `<root>/profiles.json`, shared by the UI and the dictation service.
pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(FILE_NAME)
    }

    /// Missing, unreadable, oversized or invalid files give the two default profiles.
    pub fn load(&self) -> AiSettings {
        let path = self.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
            _ => return AiSettings::default(),
        };
        if metadata.len() > MAX_FILE_BYTES {
            return AiSettings::default();
        }
        let file = match File::open(path) {
            Ok(file) => file,
            Err(_) => return AiSettings::default(),
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || u64::try_from(bytes.len()).is_ok_and(|length| length > MAX_FILE_BYTES)
        {
            return AiSettings::default();
        }
        let stored = match serde_json::from_slice::<StoredSettings>(&bytes) {
            Ok(stored)
                if stored.version == VERSION || stored.version == VERSION_WITHOUT_VIBE_CODING =>
            {
                stored
            }
            _ => return AiSettings::default(),
        };
        let mut profiles = stored.profiles;
        if stored.version == VERSION_WITHOUT_VIBE_CODING
            && profiles.len() < MAX_PROFILES
            && profiles.iter().all(|profile| profile.id != VIBE_CODING_ID)
        {
            profiles.push(vibe_coding());
        }
        let settings = AiSettings {
            enabled: stored.enabled,
            provider: stored.provider,
            active: stored.active,
            profiles,
        };
        normalize(&settings).unwrap_or_default()
    }

    pub fn save(&self, settings: &AiSettings) -> Result<AiSettings> {
        let settings = normalize(settings)?;
        let stored = StoredSettings {
            version: VERSION,
            enabled: settings.enabled,
            provider: settings.provider,
            active: settings.active.clone(),
            profiles: settings.profiles.clone(),
        };
        let bytes =
            serde_json::to_vec(&stored).map_err(|_| invalid("could not encode the AI profiles"))?;
        fs::create_dir_all(&self.root)?;
        crate::install::atomic_write(&self.path(), &bytes)?;
        Ok(settings)
    }

    /// `id = None` creates a profile; an existing id updates it in place. `color = None`
    /// keeps an existing profile's colour and gives a new one the first unused colour.
    pub fn save_profile(
        &self,
        id: Option<&str>,
        name: &str,
        guardrails: &str,
        model: Option<&str>,
        color: Option<&str>,
    ) -> Result<AiSettings> {
        let mut settings = self.load();
        match id {
            Some(id) => {
                let profile = settings
                    .profiles
                    .iter_mut()
                    .find(|profile| profile.id == id)
                    .ok_or_else(|| invalid("profile not found"))?;
                profile.name = name.to_owned();
                profile.guardrails = guardrails.to_owned();
                profile.model = model.map(str::to_owned);
                if let Some(color) = color {
                    profile.color = Some(color.to_owned());
                }
            }
            None => {
                if settings.profiles.len() >= MAX_PROFILES {
                    return Err(invalid(format!(
                        "at most {MAX_PROFILES} profiles are allowed"
                    )));
                }
                let mut index = settings.profiles.len();
                let id = loop {
                    index += 1;
                    let candidate = format!("profile-{index}");
                    if !settings
                        .profiles
                        .iter()
                        .any(|profile| profile.id == candidate)
                    {
                        break candidate;
                    }
                };
                let color = color.map(str::to_owned).unwrap_or_else(|| {
                    let used: Vec<&str> = settings
                        .profiles
                        .iter()
                        .enumerate()
                        .map(|(index, profile)| profile.display_color(index))
                        .collect();
                    let count = settings.profiles.len();
                    PALETTE
                        .iter()
                        .find(|color| !used.contains(color))
                        .unwrap_or(&PALETTE[count % PALETTE.len()])
                        .to_string()
                });
                settings.profiles.push(Profile {
                    id,
                    name: name.to_owned(),
                    guardrails: guardrails.to_owned(),
                    model: model.map(str::to_owned),
                    color: Some(color),
                });
            }
        }
        self.save(&settings)
    }

    pub fn delete_profile(&self, id: &str) -> Result<AiSettings> {
        let mut settings = self.load();
        if !settings.profiles.iter().any(|profile| profile.id == id) {
            return Err(invalid("profile not found"));
        }
        if settings.profiles.len() == 1 {
            return Err(invalid("keep at least one profile"));
        }
        settings.profiles.retain(|profile| profile.id != id);
        if settings.active == id {
            let next = settings.profiles.first().map(|profile| profile.id.clone());
            if let Some(next) = next {
                settings.active = next;
            }
        }
        self.save(&settings)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<AiSettings> {
        let mut settings = self.load();
        settings.enabled = enabled;
        self.save(&settings)
    }

    pub fn set_provider(&self, provider: Provider) -> Result<AiSettings> {
        let mut settings = self.load();
        settings.provider = provider;
        self.save(&settings)
    }

    pub fn set_active(&self, id: &str) -> Result<AiSettings> {
        let mut settings = self.load();
        if !settings.profiles.iter().any(|profile| profile.id == id) {
            return Err(invalid("profile not found"));
        }
        settings.active = id.to_owned();
        self.save(&settings)
    }
}
