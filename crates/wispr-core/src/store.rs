//! Shared model layout: `<root>/models/<id>/…` and `<root>/active-model.json`
//! (`{"version":1,"id":"<id>"}`). Partial, old and deleting directories are
//! transaction artifacts, never installed models. Active state is atomically replaced.
//! Each model directory also holds `ENTRY_FILE`, the list entry it was installed with, so a
//! model that a newer list drops, or changes, keeps working with the files it has.
use crate::download::{
    model_directory_complete, remove_path_without_following_symlink, sync_directory,
};
use crate::manifest::{ModelEntry, ModelId, ModelKind, ModelManifest};
use crate::{CoreError, Result};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

const MAX_ACTIVE_BYTES: u64 = 4096;
const MAX_ENTRY_BYTES: u64 = 64 * 1024;
/// Starts with a dot, which no model file name may, so it can't clash with one.
pub const ENTRY_FILE: &str = ".entry.json";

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

    /// Installed models: those of `catalog` first, in its order, then ones it no longer lists.
    pub fn installed(&self, catalog: &ModelManifest) -> Vec<ModelId> {
        let mut ids: Vec<ModelId> = catalog
            .models()
            .iter()
            .map(|entry| entry.id().clone())
            .filter(|id| self.entry(catalog, id).is_some())
            .collect();
        // No models directory, or an unreadable name, simply means no model there.
        let mut others: Vec<ModelId> = fs::read_dir(self.models_dir())
            .into_iter()
            .flatten()
            .filter_map(|dir| ModelId::try_from(dir.ok()?.file_name().into_string().ok()?).ok())
            .filter(|id| !ids.contains(id) && self.entry(catalog, id).is_some())
            .collect();
        others.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        ids.extend(others);
        ids
    }

    /// The entry an installed model runs with: the one saved at install time, or, for a model
    /// installed before entries were saved, the one in `catalog`. `None` when not installed.
    pub fn entry(&self, catalog: &ModelManifest, id: &ModelId) -> Option<ModelEntry> {
        self.saved_entry(id)
            .or_else(|| {
                catalog
                    .models()
                    .iter()
                    .find(|entry| entry.id() == id)
                    .cloned()
            })
            .filter(|entry| self.is_installed(entry))
    }

    /// A missing, oversized or invalid saved entry counts as none; `entry` then uses the list.
    fn saved_entry(&self, id: &ModelId) -> Option<ModelEntry> {
        let path = self.model_dir(id).join(ENTRY_FILE);
        let metadata = fs::symlink_metadata(&path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_ENTRY_BYTES {
            return None;
        }
        let mut json = String::new();
        File::open(path)
            .ok()?
            .take(MAX_ENTRY_BYTES)
            .read_to_string(&mut json)
            .ok()?;
        ModelEntry::parse(&json)
            .ok()
            .filter(|entry| entry.id() == id)
    }

    /// Installed models of `kind`: those of `catalog` first, in its order, then unlisted ones.
    pub fn installed_for(&self, catalog: &ModelManifest, kind: ModelKind) -> Vec<ModelId> {
        self.installed(catalog)
            .into_iter()
            .filter(|id| {
                self.entry(catalog, id)
                    .is_some_and(|entry| entry.kind() == kind)
            })
            .collect()
    }

    fn active_file(&self, kind: ModelKind) -> PathBuf {
        self.root.join(match kind {
            ModelKind::Stt => "active-model.json",
            ModelKind::Tts => "active-tts-model.json",
        })
    }

    fn active_id(&self, kind: ModelKind) -> Option<ModelId> {
        let path = self.active_file(kind);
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

    pub fn active(&self, catalog: &ModelManifest) -> Option<ModelEntry> {
        self.active_for(catalog, ModelKind::Stt)
    }

    pub fn active_for(&self, catalog: &ModelManifest, kind: ModelKind) -> Option<ModelEntry> {
        self.entry(catalog, &self.active_id(kind)?)
            .filter(|entry| entry.kind() == kind)
    }

    pub fn activate(&self, catalog: &ModelManifest, id: &ModelId) -> Result<()> {
        self.activate_for(catalog, ModelKind::Stt, id)
    }

    pub fn activate_for(
        &self,
        catalog: &ModelManifest,
        kind: ModelKind,
        id: &ModelId,
    ) -> Result<()> {
        let entry = self.entry(catalog, id).ok_or_else(|| {
            if catalog.models().iter().any(|entry| entry.id() == id) {
                CoreError::ModelNotInstalled(id.to_string())
            } else {
                CoreError::UnknownModel(id.to_string())
            }
        })?;
        if entry.kind() != kind {
            return Err(CoreError::WrongModelKind);
        }
        fs::create_dir_all(&self.root)?;
        let bytes = serde_json::to_vec(&serde_json::json!({"version": 1, "id": id.as_str()}))
            .map_err(|error| CoreError::InvalidManifest(error.to_string()))?;
        crate::install::atomic_write(&self.active_file(kind), &bytes)
    }

    pub fn delete(&self, catalog: &ModelManifest, id: &ModelId) -> Result<()> {
        if self.saved_entry(id).is_none() && !catalog.models().iter().any(|entry| entry.id() == id)
        {
            return Err(CoreError::UnknownModel(id.to_string()));
        }
        // Cleared first: a failed delete leaves an installed model that is not active,
        // never an active state pointing at a model whose files are moving or gone.
        self.clear_active(id)?;
        let source = self.model_dir(id);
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
        for kind in [ModelKind::Stt, ModelKind::Tts] {
            if self.active_id(kind).as_ref() != Some(id) {
                continue;
            }
            match fs::remove_file(self.active_file(kind)) {
                Ok(()) => sync_directory(&self.root)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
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
