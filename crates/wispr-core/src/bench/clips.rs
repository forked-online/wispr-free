use crate::{manifest::SafeFileName, CoreError, Result};
use serde::Deserialize;
use std::{fs, io::Read, path::Path};

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

/// One recording with its reference text. Empty text means silence.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub file: SafeFileName,
    pub duration_s: f64,
    pub text: String,
    pub condition: String,
    pub license: String,
    pub source: String,
}

pub fn load_clips(dir: impl AsRef<Path>) -> Result<Vec<Clip>> {
    let mut bytes = Vec::with_capacity(16 * 1024);
    let limit = MAX_MANIFEST_BYTES as u64 + 1;
    fs::File::open(dir.as_ref().join("manifest.json"))?
        .take(limit)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(CoreError::InvalidManifest("manifest exceeds 1 MiB".into()));
    }
    let clips: Vec<Clip> = serde_json::from_slice(&bytes)
        .map_err(|error| CoreError::InvalidManifest(error.to_string()))?;
    if clips.is_empty() {
        return Err(CoreError::InvalidManifest("clips must not be empty".into()));
    }
    if clips
        .iter()
        .any(|clip| !clip.duration_s.is_finite() || clip.duration_s <= 0.0)
    {
        return Err(CoreError::InvalidManifest(
            "clip duration must be finite and positive".into(),
        ));
    }
    Ok(clips)
}
