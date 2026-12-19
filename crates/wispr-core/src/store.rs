//! Shared model layout: `<root>/models/<id>/…` and `<root>/active-model.json`
//! (`{"version":1,"id":"<id>"}`). Partial, old and deleting directories are
//! transaction artifacts, never installed models. Active state is atomically replaced.
use crate::download::{
    model_directory_complete, remove_path_without_following_symlink, sync_directory,
};
use crate::manifest::{ModelEntry, ModelId, ModelManifest};
use crate::{CoreError, Result};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

const MAX_ACTIVE_BYTES: u64 = 4096;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveState {
    version: u32,
    id: String,
}

/// Owns the file layout shared by the UI and dictation processes.
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn model_dir(&self, id: &ModelId) -> PathBuf {
        self.models_dir().join(id.as_str())
    }

    pub fn is_installed(&self, entry: &ModelEntry) -> bool {
        model_directory_complete(entry, &self.model_dir(entry.id()))
    }

    pub fn installed(&self, manifest: &ModelManifest) -> Vec<ModelId> {
        manifest
            .models()
            .iter()
            .filter(|entry| self.is_installed(entry))
            .map(|entry| entry.id().clone())
            .collect()
    }

    fn active_id(&self) -> Option<ModelId> {
        let path = self.root.join("active-model.json");
        let metadata = fs::symlink_metadata(&path).ok()?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > MAX_ACTIVE_BYTES
        {
            return None;
        }
        let file = File::open(path).ok()?;
        let mut bytes = Vec::with_capacity(usize::try_from(MAX_ACTIVE_BYTES + 1).ok()?);
        file.take(MAX_ACTIVE_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if u64::try_from(bytes.len()).ok()? > MAX_ACTIVE_BYTES {
            return None;
        }
        let state: ActiveState = serde_json::from_slice(&bytes).ok()?;
        if state.version != 1 {
            return None;
        }
        ModelId::try_from(state.id).ok()
    }

    pub fn active<'a>(&self, manifest: &'a ModelManifest) -> Option<&'a ModelEntry> {
        let id = self.active_id()?;
        manifest
            .models()
            .iter()
            .find(|entry| entry.id() == &id && self.is_installed(entry))
    }

    pub fn activate(&self, manifest: &ModelManifest, id: &ModelId) -> Result<()> {
        let entry = manifest
            .models()
            .iter()
            .find(|entry| entry.id() == id)
            .ok_or_else(|| CoreError::UnknownModel(id.to_string()))?;
        if !self.is_installed(entry) {
            return Err(CoreError::ModelNotInstalled(id.to_string()));
        }
        fs::create_dir_all(&self.root)?;
        let bytes = serde_json::to_vec(&serde_json::json!({"version": 1, "id": id.as_str()}))
            .map_err(|error| CoreError::InvalidManifest(error.to_string()))?;
        crate::install::atomic_write(&self.root.join("active-model.json"), &bytes)
    }

    pub fn delete(&self, manifest: &ModelManifest, id: &ModelId) -> Result<()> {
        let Some(entry) = manifest.models().iter().find(|entry| entry.id() == id) else {
            return Err(CoreError::UnknownModel(id.to_string()));
        };
        // Cleared first: a failed delete leaves an installed model that is not active,
        // never an active state pointing at a model whose files are moving or gone.
        self.clear_active(entry.id())?;
        let source = self.model_dir(entry.id());
        let deleting = self.models_dir().join(format!("{}.deleting", id));
        remove_path_without_following_symlink(&deleting)?;
        match fs::symlink_metadata(&source) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
            Ok(_) => {
                fs::create_dir_all(self.models_dir())?;
                fs::rename(&source, &deleting)?;
                sync_directory(&self.models_dir())?;
                remove_path_without_following_symlink(&deleting)?;
                sync_directory(&self.models_dir())?;
            }
        }
        Ok(())
    }

    fn clear_active(&self, id: &ModelId) -> Result<()> {
        if self.active_id().as_ref() != Some(id) {
            return Ok(());
        }
        match fs::remove_file(self.root.join("active-model.json")) {
            Ok(()) => sync_directory(&self.root),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn bytes_used(&self) -> Result<u64> {
        let mut total = 0u64;
        let models = self.models_dir();
        let entries = match fs::read_dir(&models) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error.into()),
        };
        let mut pending = entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        while let Some(path) = pending.pop() {
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_file() {
                total = total
                    .checked_add(metadata.len())
                    .ok_or(CoreError::TooLarge { limit: u64::MAX })?;
            } else if metadata.is_dir() {
                let children = match fs::read_dir(path) {
                    Ok(children) => children,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.into()),
                };
                pending.extend(
                    children
                        .map(|entry| entry.map(|entry| entry.path()))
                        .collect::<std::io::Result<Vec<_>>>()?,
                );
            }
        }
        Ok(total)
    }
}
