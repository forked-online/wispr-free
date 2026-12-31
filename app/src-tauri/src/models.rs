use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use wispr_core::huggingface::{self, Problem};
use wispr_core::manifest::{ModelEntry, ModelId, ModelKind, ModelManifest, Status, Tier};
use wispr_core::store::ModelStore;
use wispr_core::tts_prefs::{TtsSettings, TtsSettingsPatch, TtsSettingsStore};
use wispr_core::tts_speakers::{self, SpeakerInfo};
use wispr_core::{catalog, download};
use wispr_core::{CoreError, Result as CoreResult};

use crate::error::{ApiError, ApiResult, ErrorKind};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// The last good fetched list, next to the models.
const CATALOG_FILE: &str = "catalog.json";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    id: String,
    kind: ModelKind,
    /// The engine type, as in models.json.
    engine: String,
    tier: Tier,
    status: Status,
    /// The display name for a model outside the bundled list.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    languages: Vec<String>,
    license: String,
    attribution: String,
    size_bytes: u64,
    state: ModelState,
    recommended: bool,
    /// False for a downloaded model that the current list no longer offers.
    in_catalog: bool,
    /// Time the last "Compare on your phone" run took to transcribe or, for a voice, to speak.
    #[serde(skip_serializing_if = "Option::is_none")]
    measured_ms: Option<u64>,
    /// Voices only: length of the speech made in `measured_ms`.
    #[serde(skip_serializing_if = "Option::is_none")]
    measured_audio_ms: Option<u64>,
    /// Voices only: time to the first audio.
    #[serde(skip_serializing_if = "Option::is_none")]
    measured_ttfa_ms: Option<u64>,
    /// Peak memory of the last Compare run; absent when not measured or not reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    peak_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ModelState {
    NotDownloaded,
    Ready,
    Active,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    id: String,
    done_bytes: u64,
    total_bytes: u64,
}

struct DownloadSlot {
    cancellation: Mutex<Option<Arc<AtomicBool>>>,
}

pub struct ModelsState {
    root: PathBuf,
    catalog: Arc<Mutex<ModelManifest>>,
    downloads: Arc<DownloadSlot>,
    /// Entries checked from Hugging Face, kept until downloaded or the app quits.
    /// Whoever holds both locks takes `catalog` first.
    pending: Arc<Mutex<HashMap<ModelId, ModelEntry>>>,
}

impl ModelsState {
    pub fn new(root: PathBuf) -> CoreResult<Self> {
        let bundled = ModelManifest::bundled()?;
        let catalog = match catalog::load(bundled.clone(), &root.join(CATALOG_FILE)) {
            Ok(catalog) => catalog,
            Err(error) => {
                eprintln!("Ignoring the cached model list: {error}");
                bundled
            }
        };
        Ok(Self {
            root,
            catalog: Arc::new(Mutex::new(catalog)),
            downloads: Arc::new(DownloadSlot {
                cancellation: Mutex::new(None),
            }),
            pending: Arc::new(Mutex::new(HashMap::new())),
        })
    }
}

impl ModelsState {
    fn catalog(&self) -> ModelManifest {
        lock(&self.catalog).clone()
    }

    pub(crate) fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// For Compare, which transcribes. Ids come from the WebView: each must be a speech-to-text
    /// model installed on this phone. A repeated id counts once.
    pub(crate) fn installed_ids(&self, raw: &[String]) -> ApiResult<Vec<String>> {
        self.installed_of(ModelKind::Stt, raw)
    }

    /// The same for the comparison of voices.
    pub(crate) fn installed_tts_ids(&self, raw: &[String]) -> ApiResult<Vec<String>> {
        self.installed_of(ModelKind::Tts, raw)
    }

    /// A preview is for one voice, downloaded but not necessarily in use.
    pub(crate) fn installed_voice(&self, raw: &str) -> ApiResult<ModelEntry> {
        self.installed_entry(ModelKind::Tts, raw)
    }

    fn installed_of(&self, kind: ModelKind, raw: &[String]) -> ApiResult<Vec<String>> {
        let mut seen = HashSet::new();
        raw.iter()
            .filter(|raw| seen.insert(raw.as_str()))
            .map(|raw| Ok(self.installed_entry(kind, raw)?.id().to_string()))
            .collect()
    }

    fn installed_entry(&self, kind: ModelKind, raw: &str) -> ApiResult<ModelEntry> {
        let (store, manifest) = (ModelStore::new(&self.root), self.catalog());
        let id = installed_or_listed_id(&store, &manifest, raw)?;
        store
            .entry(&manifest, &id)
            .filter(|entry| entry.kind() == kind)
            .ok_or_else(|| ApiError {
                kind: ErrorKind::NotInstalled,
                message: "not a downloaded model of this kind".into(),
            })
    }

    /// The speakers of a downloaded voice.
    fn voice_speakers(&self, raw: &str) -> ApiResult<Vec<SpeakerInfo>> {
        let entry = self.installed_voice(raw)?;
        tts_speakers::tts_model_speakers(&ModelStore::new(&self.root), &entry).map_err(api_error)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One `<key>: <n> kB` value of `/proc/meminfo`, in bytes. `None` for a missing key, another
/// unit, zero, overflow or a file larger than 64 KiB.
pub(crate) fn meminfo_bytes(meminfo: &str, key: &str) -> Option<u64> {
    if meminfo.len() > 64 * 1024 {
        return None;
    }
    let rest = meminfo
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?;
    let mut parts = rest.split_ascii_whitespace();
    let kib = parts.next()?.parse::<u64>().ok()?;
    if parts.next()? != "kB" || parts.next().is_some() || kib == 0 {
        return None;
    }
    kib.checked_mul(1024)
}

/// The text of `/proc/meminfo`, read up to one byte past the parser's bound.
pub(crate) fn read_meminfo() -> std::io::Result<String> {
    let file = std::fs::File::open("/proc/meminfo")?;
    let mut text = String::with_capacity(64 * 1024);
    file.take(64 * 1024 + 1).read_to_string(&mut text)?;
    Ok(text)
}

fn total_ram_bytes() -> u64 {
    match read_meminfo()
        .ok()
        .and_then(|text| meminfo_bytes(&text, "MemTotal"))
    {
        Some(bytes) => bytes,
        None => {
            eprintln!(
                "Could not read total system RAM from /proc/meminfo; recommending for 0 bytes"
            );
            0
        }
    }
}

/// Ids come from the WebView: only one that is in the manifest goes any further.
fn known_id(manifest: &ModelManifest, raw: &str) -> ApiResult<ModelId> {
    manifest
        .models()
        .iter()
        .map(ModelEntry::id)
        .find(|id| id.as_str() == raw)
        .cloned()
        .ok_or_else(|| ApiError {
            kind: ErrorKind::UnknownModel,
            message: "the model is not in the manifest".into(),
        })
}

/// For activate and delete: also a downloaded model that the current list no longer has.
fn installed_or_listed_id(
    store: &ModelStore,
    manifest: &ModelManifest,
    raw: &str,
) -> ApiResult<ModelId> {
    known_id(manifest, raw).or_else(|error| {
        ModelId::try_from(raw.to_owned())
            .ok()
            .filter(|id| store.entry(manifest, id).is_some())
            .ok_or(error)
    })
}

fn api_error(error: CoreError) -> ApiError {
    let kind = match &error {
        CoreError::Io(error) if error.kind() == std::io::ErrorKind::StorageFull => {
            ErrorKind::Storage
        }
        CoreError::Http(_) | CoreError::Truncated { .. } | CoreError::TooLarge { .. } => {
            ErrorKind::Network
        }
        CoreError::ChecksumMismatch => ErrorKind::Checksum,
        CoreError::Cancelled => ErrorKind::Cancelled,
        CoreError::ModelNotInstalled(_) => ErrorKind::NotInstalled,
        CoreError::UnknownModel(_) => ErrorKind::UnknownModel,
        // Listed one by one so that a new core error has to be mapped here.
        CoreError::Io(_)
        | CoreError::InvalidManifest(_)
        | CoreError::InvalidProfiles(_)
        | CoreError::InvalidTtsSettings(_)
        | CoreError::WrongModelKind
        | CoreError::InvalidAudio
        | CoreError::NoSpeech
        | CoreError::Transcription(_)
        | CoreError::Synthesis(_) => ErrorKind::Internal,
    };
    ApiError {
        kind,
        message: error.to_string(),
    }
}

/// Runs disk and network work on its own thread, so the UI never waits for it.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CoreResult<T> + Send + 'static,
) -> ApiResult<T> {
    match tauri::async_runtime::spawn_blocking(work).await {
        Ok(result) => result.map_err(api_error),
        Err(error) => Err(ApiError {
            kind: ErrorKind::Internal,
            message: error.to_string(),
        }),
    }
}

fn size_bytes(entry: &ModelEntry) -> Option<u64> {
    entry
        .files()
        .iter()
        .try_fold(0u64, |sum, file| sum.checked_add(file.size_bytes()))
}

/// The `type` of an engine in models.json.
fn engine_type(entry: &ModelEntry) -> CoreResult<String> {
    let engine = serde_json::to_value(entry.engine())
        .map_err(|error| CoreError::InvalidManifest(error.to_string()))?;
    Ok(engine["type"].as_str().unwrap_or_default().to_owned())
}

fn list_models_at(
    root: &std::path::Path,
    manifest: &ModelManifest,
    ram: u64,
) -> CoreResult<Vec<ModelView>> {
    let store = ModelStore::new(root);
    let active = |kind| {
        store
            .active_for(manifest, kind)
            .map(|entry| entry.id().clone())
    };
    let active = [active(ModelKind::Stt), active(ModelKind::Tts)];
    let speech = wispr_core::compare::load(root);
    let voices = wispr_core::tts_compare::load(root);
    let bundled = ModelManifest::bundled()?;
    let installed: Vec<ModelEntry> = store
        .installed(manifest)
        .iter()
        .filter_map(|id| store.entry(manifest, id))
        .collect();
    let on_phone = |id: &ModelId| installed.iter().find(|entry| entry.id() == id);
    // A list that reuses an installed id for the other kind means a different model. The one on
    // the phone is what runs, so it is shown, as one the list dropped, until it is deleted.
    let visible = manifest
        .clone()
        .filtered(|entry| on_phone(entry.id()).is_none_or(|own| own.kind() == entry.kind()));
    let listed = visible.models();
    // Only among those, or a hidden winner would leave its kind without a recommendation.
    let recommended = [
        wispr_core::compare::recommend(&visible, ram, &speech),
        wispr_core::tts_compare::recommend(&visible, ram, &voices),
    ]
    .map(|entry| entry.map(ModelEntry::id));
    let dropped = installed
        .iter()
        .filter(|own| !listed.iter().any(|entry| entry.id() == own.id()));
    listed
        .iter()
        .map(|entry| (entry, true))
        .chain(dropped.map(|entry| (entry, false)))
        .map(|(entry, in_catalog)| {
            let own = on_phone(entry.id());
            // Each kind has its own results; the other's say nothing about a model.
            let id = entry.id().as_str();
            let speech = speech
                .iter()
                .find(|m| entry.kind() == ModelKind::Stt && m.id == id);
            let voice = voices
                .iter()
                .find(|m| entry.kind() == ModelKind::Tts && m.id == id);
            let state = if active.iter().flatten().any(|id| id == entry.id()) {
                ModelState::Active
            } else if own.is_some() {
                ModelState::Ready
            } else {
                ModelState::NotDownloaded
            };
            Ok(ModelView {
                id: entry.id().to_string(),
                kind: entry.kind(),
                engine: engine_type(own.unwrap_or(entry))?,
                tier: entry.tier(),
                status: entry.status(),
                name: entry
                    .name()
                    .filter(|_| {
                        !bundled
                            .models()
                            .iter()
                            .any(|model| model.id() == entry.id() && model.kind() == entry.kind())
                    })
                    .map(str::to_owned),
                languages: entry.languages().to_vec(),
                license: entry.license().to_owned(),
                attribution: entry.attribution().to_owned(),
                // The files on the phone, which a newer list entry may no longer describe.
                size_bytes: size_bytes(own.unwrap_or(entry))
                    .ok_or(CoreError::TooLarge { limit: u64::MAX })?,
                state,
                recommended: in_catalog && recommended.contains(&Some(entry.id())),
                in_catalog,
                measured_ms: speech
                    .map(|m| m.transcribe_ms)
                    .or(voice.map(|m| m.synth_ms)),
                measured_audio_ms: voice.map(|m| m.audio_ms),
                measured_ttfa_ms: voice.map(|m| m.ttfa_ms),
                peak_bytes: speech
                    .map_or_else(|| voice.and_then(|m| m.peak_bytes), |m| m.peak_bytes),
            })
        })
        .collect()
}

/// Makes a downloaded model the active one of its own kind.
fn activate_at(store: &ModelStore, manifest: &ModelManifest, id: &ModelId) -> CoreResult<()> {
    let entry = store
        .entry(manifest, id)
        .ok_or_else(|| CoreError::ModelNotInstalled(id.to_string()))?;
    store.activate_for(manifest, entry.kind(), id)
}

/// The first downloaded model of a kind is used right away; the other kind keeps its own.
fn activate_if_none(
    store: &ModelStore,
    manifest: &ModelManifest,
    entry: &ModelEntry,
) -> CoreResult<()> {
    if store.active_for(manifest, entry.kind()).is_none() {
        store.activate_for(manifest, entry.kind(), entry.id())?;
    }
    Ok(())
}

/// The old path, by listed id; the tests of activation after a download go through it.
#[cfg(test)]
fn download_and_activate<F>(
    store: &ModelStore,
    manifest: &ModelManifest,
    id: &ModelId,
    download: F,
) -> CoreResult<()>
where
    F: FnOnce(&ModelEntry, &std::path::Path) -> CoreResult<()>,
{
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id() == id)
        .ok_or_else(|| CoreError::UnknownModel(id.to_string()))?;
    download_entry_and_activate(store, manifest, &Mutex::default(), entry, download)
}

/// What Check found: the model as the list would show it, its engine and its files.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HfPreview {
    kind: ModelKind,
    model: ModelView,
    repo: String,
    engine: String,
    files: Vec<HfFile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct HfFile {
    name: String,
    size_bytes: u64,
}

/// Either a preview, or the reason the link can't be added (`Problem::kind`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HfCheck {
    Ready { preview: Box<HfPreview> },
    Refused { problem: &'static str },
}

fn hf_preview(entry: &ModelEntry) -> CoreResult<HfPreview> {
    let engine = engine_type(entry)?;
    Ok(HfPreview {
        kind: entry.kind(),
        model: ModelView {
            id: entry.id().to_string(),
            kind: entry.kind(),
            engine: engine.clone(),
            tier: entry.tier(),
            status: entry.status(),
            name: entry.name().map(str::to_owned),
            languages: entry.languages().to_vec(),
            license: entry.license().to_owned(),
            attribution: entry.attribution().to_owned(),
            size_bytes: size_bytes(entry).ok_or(CoreError::TooLarge { limit: u64::MAX })?,
            state: ModelState::NotDownloaded,
            recommended: false,
            in_catalog: false,
            measured_ms: None,
            measured_audio_ms: None,
            measured_ttfa_ms: None,
            peak_bytes: None,
        },
        repo: entry
            .attribution()
            .strip_suffix(" on Hugging Face")
            .unwrap_or(entry.attribution())
            .to_owned(),
        engine,
        files: entry
            .files()
            .iter()
            .map(|file| HfFile {
                name: file.name().as_str().to_owned(),
                size_bytes: file.size_bytes(),
            })
            .collect(),
    })
}

/// Checks `link` and keeps the entry for `download_model`. A refusal is an answer, not an error.
fn check_hf_model_at(
    root: &std::path::Path,
    catalog: &Mutex<ModelManifest>,
    pending: &Mutex<HashMap<ModelId, ModelEntry>>,
    link: &str,
    check: impl FnOnce(&str, &[ModelEntry]) -> Result<ModelEntry, Problem>,
) -> CoreResult<HfCheck> {
    let store = ModelStore::new(root);
    let installed = |manifest: &ModelManifest| -> Vec<ModelEntry> {
        let ids = store.installed(manifest);
        ids.iter()
            .filter_map(|id| store.entry(manifest, id))
            .collect()
    };
    // Not under the locks: this asks the network, and other checks, downloads and a refresh of
    // the list go on.
    let snapshot = lock(catalog).clone();
    let checked = check(link, &installed(&snapshot));
    // Both are held until the entry is pending, so no other model can get its id in between.
    let manifest = lock(catalog);
    let mut pending = lock(pending);
    let reserved = checked.and_then(|entry| {
        // Read again, because any of those may have ended meanwhile. A download leaves `pending`
        // only once it is installed, so under the lock no model is missed.
        let mut reserved = manifest.models().to_vec();
        reserved.extend(pending.values().cloned());
        huggingface::reserve(entry, &installed(&manifest), &reserved)
    });
    match reserved {
        Ok(entry) => {
            let preview = Box::new(hf_preview(&entry)?);
            pending.insert(entry.id().clone(), entry);
            Ok(HfCheck::Ready { preview })
        }
        Err(problem) => {
            eprintln!("Hugging Face link refused: {problem}");
            Ok(HfCheck::Refused {
                problem: problem.kind(),
            })
        }
    }
}

/// The model of the card the user tapped: a listed one, or one checked from Hugging Face since
/// the app started. A refreshed list can bring a model with the id of a checked one, so the id
/// alone doesn't tell, and neither ever stands in for the other.
fn requested_entry(
    manifest: &ModelManifest,
    pending: &Mutex<HashMap<ModelId, ModelEntry>>,
    raw: &str,
    in_catalog: bool,
) -> ApiResult<ModelEntry> {
    let has_id = |entry: &&ModelEntry| entry.id().as_str() == raw;
    let entry = if in_catalog {
        manifest.models().iter().find(has_id).cloned()
    } else {
        lock(pending).values().find(has_id).cloned()
    };
    entry.ok_or_else(|| ApiError {
        kind: ErrorKind::UnknownModel,
        message: "the model is neither listed nor checked".into(),
    })
}

/// Like `download_and_activate`, for an entry that may come from Hugging Face. Nothing with its
/// id is pending any more, also not another model: that one would be downloaded over this one.
fn download_entry_and_activate<F>(
    store: &ModelStore,
    manifest: &ModelManifest,
    pending: &Mutex<HashMap<ModelId, ModelEntry>>,
    entry: &ModelEntry,
    download: F,
) -> CoreResult<()>
where
    F: FnOnce(&ModelEntry, &std::path::Path) -> CoreResult<()>,
{
    download(entry, &store.models_dir())?;
    lock(pending).remove(entry.id());
    activate_if_none(store, manifest, entry)
}

/// Only when the user taps Check: asks Hugging Face about the link.
#[tauri::command]
pub async fn check_hf_model(state: State<'_, ModelsState>, link: String) -> ApiResult<HfCheck> {
    let (root, catalog) = (state.root.clone(), state.catalog.clone());
    let pending = state.pending.clone();
    blocking(move || check_hf_model_at(&root, &catalog, &pending, &link, huggingface::check)).await
}

#[tauri::command]
pub async fn list_models(state: State<'_, ModelsState>) -> ApiResult<Vec<ModelView>> {
    let (root, manifest) = (state.root.clone(), state.catalog());
    blocking(move || list_models_at(&root, &manifest, total_ram_bytes())).await
}

/// Fetches the list once; an error leaves the last good list in place.
fn refresh_catalog_at(
    current: &Mutex<ModelManifest>,
    cache: &std::path::Path,
    fetch: impl FnOnce() -> CoreResult<String>,
) -> CoreResult<()> {
    let snapshot = lock(current).clone();
    if let Some(newer) = catalog::refresh(&snapshot, cache, &fetch()?)? {
        let mut current = lock(current);
        if newer.revision() > current.revision() {
            *current = newer;
        }
    }
    Ok(())
}

/// Called when the user opens the catalog or taps Refresh; never in the background.
#[tauri::command]
pub async fn refresh_catalog(state: State<'_, ModelsState>) -> ApiResult<()> {
    let (current, cache) = (state.catalog.clone(), state.root.join(CATALOG_FILE));
    blocking(move || refresh_catalog_at(&current, &cache, catalog::fetch)).await
}

/// Holds the only download slot and frees it when dropped: after success, an error or a panic.
struct DownloadLease {
    slot: Arc<DownloadSlot>,
    cancellation: Arc<AtomicBool>,
}

impl DownloadLease {
    fn acquire(slot: Arc<DownloadSlot>) -> ApiResult<Self> {
        let cancellation = Arc::new(AtomicBool::new(false));
        let mut current = lock(&slot.cancellation);
        if current.is_some() {
            return Err(ApiError {
                kind: ErrorKind::Busy,
                message: "another model download is running".into(),
            });
        }
        *current = Some(cancellation.clone());
        Ok(Self {
            slot: slot.clone(),
            cancellation,
        })
    }
}

impl Drop for DownloadLease {
    fn drop(&mut self) {
        let mut current = lock(&self.slot.cancellation);
        if current
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &self.cancellation))
        {
            *current = None;
        }
    }
}

/// Returns when the download has finished; "download-progress" events arrive meanwhile.
/// `in_catalog` is that of the `ModelView` the user tapped.
#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    state: State<'_, ModelsState>,
    id: String,
    in_catalog: bool,
) -> ApiResult<()> {
    let manifest = state.catalog();
    let entry = requested_entry(&manifest, &state.pending, &id, in_catalog)?;
    let id = entry.id().clone();
    let pending = state.pending.clone();
    let store = ModelStore::new(&state.root);
    let lease = DownloadLease::acquire(state.downloads.clone())?;
    blocking(move || {
        let is_cancelled = || lease.cancellation.load(Ordering::Acquire);
        let mut last_emit: Option<Instant> = None;
        let mut on_progress = |done_bytes, total_bytes| {
            let due = last_emit.is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL);
            if !due && done_bytes != total_bytes {
                return;
            }
            last_emit = Some(Instant::now());
            let progress = DownloadProgress {
                id: id.to_string(),
                done_bytes,
                total_bytes,
            };
            // A missed progress update is no reason to stop the download.
            if let Err(error) = app.emit("download-progress", progress) {
                eprintln!("Could not report download progress: {error}");
            }
        };
        download_entry_and_activate(&store, &manifest, &pending, &entry, |entry, models_dir| {
            download::download_model(entry, models_dir, &mut on_progress, &is_cancelled)
        })
    })
    .await
}

#[tauri::command]
pub fn cancel_download(state: State<'_, ModelsState>) {
    if let Some(cancellation) = lock(&state.downloads.cancellation).as_ref() {
        cancellation.store(true, Ordering::Release);
    }
}

#[tauri::command]
pub async fn activate_model(state: State<'_, ModelsState>, id: String) -> ApiResult<()> {
    let (store, manifest) = (ModelStore::new(&state.root), state.catalog());
    let id = installed_or_listed_id(&store, &manifest, &id)?;
    blocking(move || activate_at(&store, &manifest, &id)).await
}

#[tauri::command]
pub async fn delete_model(state: State<'_, ModelsState>, id: String) -> ApiResult<()> {
    let (store, manifest) = (ModelStore::new(&state.root), state.catalog());
    let id = installed_or_listed_id(&store, &manifest, &id)?;
    blocking(move || store.delete(&manifest, &id)).await
}

/// How voices read aloud: speed, markdown cleaning and the speaker of each voice.
#[tauri::command]
pub async fn tts_settings(state: State<'_, ModelsState>) -> ApiResult<TtsSettings> {
    let store = TtsSettingsStore::new(&state.root);
    blocking(move || Ok(store.load())).await
}

/// Changes what `patch` names and answers with all settings, also those saved elsewhere meanwhile.
#[tauri::command]
pub async fn update_tts_settings(
    state: State<'_, ModelsState>,
    patch: TtsSettingsPatch,
) -> ApiResult<TtsSettings> {
    let store = TtsSettingsStore::new(&state.root);
    blocking(move || store.update(&patch)).await
}

/// Who can speak with a downloaded voice.
#[tauri::command]
pub async fn tts_model_speakers(
    state: State<'_, ModelsState>,
    id: String,
) -> ApiResult<Vec<SpeakerInfo>> {
    state.voice_speakers(&id)
}

#[tauri::command]
pub async fn storage_used(state: State<'_, ModelsState>) -> ApiResult<u64> {
    let store = ModelStore::new(&state.root);
    blocking(move || store.bytes_used()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_manifest() -> ModelManifest {
        let models = [
            ("small-standard", "standard", 10u64),
            ("small-lite", "lite", 0u64),
        ];
        let entries = models.map(|(id, tier, threshold)| serde_json::json!({
            "id": id, "tier": tier, "languages": ["en"], "license": "MIT", "attribution": "test",
            "recommend_min_ram_bytes": threshold,
            "engine": {"type":"moonshine-v2", "encoder":"model.bin", "merged_decoder":"model.bin", "tokens":"model.bin"},
            "files": [{"name":"model.bin", "url":"https://huggingface.co/test/model/resolve/0123456789abcdef0123456789abcdef01234567/model.bin",
                "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":1}]
        }));
        ModelManifest::parse(&serde_json::json!({"version":1,"models":entries}).to_string())
            .expect("valid test manifest")
    }

    fn install_test_model(root: &std::path::Path, id: &str) {
        let dir = root.join("models").join(id);
        std::fs::create_dir_all(&dir).expect("model dir");
        std::fs::write(dir.join("model.bin"), b"x").expect("model file");
    }

    /// `small_manifest` and two voices, the first of them recommended.
    fn manifest_with_voices() -> ModelManifest {
        let mut list: serde_json::Value =
            serde_json::from_str(&small_manifest().to_json().expect("json")).expect("value");
        for (id, threshold) in [("voice-one", Some(0u64)), ("voice-two", None)] {
            let mut voice = list["models"][0].clone();
            voice["id"] = id.into();
            voice["recommend_min_ram_bytes"] = serde_json::json!(threshold);
            voice["engine"] = serde_json::json!({"type":"kokoro", "model":"model.bin",
                "voices":"model.bin", "tokens":"model.bin", "lexicon":"model.bin"});
            list["models"].as_array_mut().expect("models").push(voice);
        }
        ModelManifest::parse(&list.to_string()).expect("valid mixed manifest")
    }

    fn id(raw: &str) -> ModelId {
        ModelId::try_from(raw.to_owned()).expect("valid id")
    }

    /// The ids `list_models` marks as active, and those it marks as recommended.
    fn marked(root: &std::path::Path, manifest: &ModelManifest) -> (Vec<String>, Vec<String>) {
        marked_with(root, manifest, 0)
    }

    fn marked_with(
        root: &std::path::Path,
        manifest: &ModelManifest,
        ram: u64,
    ) -> (Vec<String>, Vec<String>) {
        let views = list_models_at(root, manifest, ram).expect("views");
        let ids = |keep: &dyn Fn(&ModelView) -> bool| {
            views
                .iter()
                .filter(|view| keep(view))
                .map(|view| view.id.clone())
                .collect()
        };
        (
            ids(&|view| view.state == ModelState::Active),
            ids(&|view| view.recommended),
        )
    }

    #[test]
    fn a_speech_model_and_a_voice_are_active_and_recommended_side_by_side() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = manifest_with_voices();
        let store = ModelStore::new(root.path());
        for name in ["small-standard", "small-lite", "voice-one", "voice-two"] {
            install_test_model(root.path(), name);
        }
        let recommended = vec!["small-lite".to_owned(), "voice-one".to_owned()];
        assert_eq!(
            marked(root.path(), &manifest),
            (vec![], recommended.clone())
        );
        for (activated, active) in [
            ("voice-two", vec!["voice-two"]),
            ("small-standard", vec!["small-standard", "voice-two"]),
            ("voice-one", vec!["small-standard", "voice-one"]),
            ("small-lite", vec!["small-lite", "voice-one"]),
        ] {
            activate_at(&store, &manifest, &id(activated)).expect("activate");
            let active: Vec<String> = active.into_iter().map(str::to_owned).collect();
            assert_eq!(
                marked(root.path(), &manifest),
                (active, recommended.clone()),
                "after {activated}"
            );
        }
        store
            .delete(&manifest, &id("voice-one"))
            .expect("delete voice");
        assert_eq!(marked(root.path(), &manifest).0, ["small-lite"]);
        assert!(matches!(
            activate_at(&store, &manifest, &id("voice-one")),
            Err(CoreError::ModelNotInstalled(_))
        ));
    }

    /// Installs `entry` as a download does, with its own entry saved next to the files.
    fn install_with_entry(root: &std::path::Path, entry: &ModelEntry) {
        install_test_model(root, entry.id().as_str());
        let dir = root.join("models").join(entry.id().as_str());
        std::fs::write(
            dir.join(wispr_core::store::ENTRY_FILE),
            entry.to_json().expect("entry"),
        )
        .expect("saved entry");
    }

    /// `manifest`, with the model `id` changed by `change`, as a refreshed list may do.
    fn relisted(
        manifest: &ModelManifest,
        id: &str,
        change: impl Fn(&mut serde_json::Value),
    ) -> ModelManifest {
        let mut list: serde_json::Value =
            serde_json::from_str(&manifest.to_json().expect("json")).expect("value");
        let models = list["models"].as_array_mut().expect("models");
        change(
            models
                .iter_mut()
                .find(|model| model["id"] == id)
                .expect("listed"),
        );
        ModelManifest::parse(&list.to_string()).expect("valid new list")
    }

    #[test]
    fn an_installed_model_keeps_its_kind_when_the_list_reuses_its_id_for_the_other() {
        let old = manifest_with_voices();
        let speech = serde_json::to_value(old.models()[0].engine()).expect("engine");
        let voice = serde_json::to_value(old.models()[2].engine()).expect("engine");
        // Each id is the recommended model of its new kind, so nothing else hides a mix-up.
        for (reused, engine, kind, file, other_file) in [
            (
                "voice-one",
                &speech,
                ModelKind::Tts,
                "active-tts-model.json",
                "active-model.json",
            ),
            (
                "small-lite",
                &voice,
                ModelKind::Stt,
                "active-model.json",
                "active-tts-model.json",
            ),
        ] {
            let root = tempfile::tempdir().expect("temp dir");
            let entry = old
                .models()
                .iter()
                .find(|entry| entry.id().as_str() == reused)
                .expect("listed");
            install_with_entry(root.path(), entry);
            let new = relisted(&old, reused, |model| {
                model["engine"] = engine.clone();
                model["recommend_min_ram_bytes"] = 5u64.into();
            });
            let row = || {
                let views = list_models_at(root.path(), &new, 7).expect("views");
                let mut rows: Vec<_> = views.into_iter().filter(|v| v.id == reused).collect();
                assert_eq!(rows.len(), 1, "{reused} is shown once");
                rows.remove(0)
            };
            let ready = row();
            assert_eq!(
                (ready.kind, ready.state, ready.recommended, ready.in_catalog),
                (kind, ModelState::Ready, false, false),
                "{reused}"
            );
            // The list's own entry is hidden, so the best one that can be seen gets the badge.
            let runner_up = if kind == ModelKind::Tts {
                "small-lite"
            } else {
                "voice-one"
            };
            assert!(
                marked_with(root.path(), &new, 7)
                    .1
                    .contains(&runner_up.to_owned()),
                "{reused}"
            );

            activate_at(&ModelStore::new(root.path()), &new, &id(reused)).expect("activate");
            assert!(root.path().join(file).is_file(), "{reused}");
            assert!(!root.path().join(other_file).exists(), "{reused}");
            let active = row();
            assert_eq!((active.kind, active.state), (kind, ModelState::Active));

            // Deleting it brings the list's own entry back.
            ModelStore::new(root.path())
                .delete(&new, &id(reused))
                .expect("delete");
            let listed = row();
            assert_ne!(listed.kind, kind);
            assert_eq!(
                (listed.state, listed.recommended, listed.in_catalog),
                (ModelState::NotDownloaded, true, true)
            );
        }
    }

    #[test]
    fn a_voice_reusing_a_measured_speech_models_id_gets_none_of_its_results_or_names() {
        const REUSED: &str = "parakeet-tdt-110m-int8";
        let root = tempfile::tempdir().expect("temp dir");
        let bundled = ModelManifest::bundled().expect("bundled manifest");
        let speech = bundled
            .models()
            .iter()
            .find(|entry| entry.id().as_str() == REUSED)
            .expect("bundled");
        let dir = root.path().join("models").join(REUSED);
        std::fs::create_dir_all(&dir).expect("model dir");
        for file in speech.files() {
            // Sparse: only the size is checked.
            std::fs::File::create(dir.join(file.name().as_str()))
                .and_then(|created| created.set_len(file.size_bytes()))
                .expect("model file");
        }
        std::fs::write(
            dir.join(wispr_core::store::ENTRY_FILE),
            speech.to_json().expect("entry"),
        )
        .expect("saved entry");
        let fast = wispr_core::compare::Measurement {
            id: REUSED.into(),
            load_ms: 1,
            transcribe_ms: 100,
            peak_bytes: Some(300),
            audio_ms: 1_000,
            date: 1,
        };
        wispr_core::compare::record(root.path(), &[fast], &[]).expect("measured");
        let files: Vec<_> = speech.files().iter().map(|f| f.name().as_str()).collect();
        let new = relisted(&bundled, REUSED, |model| {
            model["engine"] = serde_json::json!({"type":"kokoro", "model":files[0],
                "voices":files[1], "tokens":files[2], "lexicon":files[3]});
            model["name"] = "Reused voice".into();
            // Only a leaked measurement could recommend it.
            model["recommend_min_ram_bytes"] = serde_json::Value::Null;
        });
        let views = |list| list_models_at(root.path(), list, 0).expect("views");
        let row = |list| {
            let row = views(list).into_iter().find(|view| view.id == REUSED);
            row.expect("shown")
        };
        // The speech model keeps its results, whether the list still has it or not.
        for (list, recommended) in [(&bundled, true), (&new, false)] {
            let row = row(list);
            assert_eq!(
                (row.kind, row.measured_ms, row.peak_bytes, row.recommended),
                (ModelKind::Stt, Some(100), Some(300), recommended)
            );
            assert_eq!(row.name, None, "the app has its own words for it");
        }

        ModelStore::new(root.path())
            .delete(&new, &id(REUSED))
            .expect("delete");
        let voice = row(&new);
        assert_eq!(
            (voice.kind, voice.measured_ms, voice.peak_bytes),
            (ModelKind::Tts, None, None)
        );
        assert_eq!(voice.name.as_deref(), Some("Reused voice"));
        assert_eq!(
            marked(root.path(), &new).1,
            ["moonshine-tiny-en-v2", "supertonic-tts-int8"]
        );
    }

    #[test]
    fn an_installed_model_shows_its_own_size_and_the_lists_newer_words() {
        let root = tempfile::tempdir().expect("temp dir");
        let old = manifest_with_voices();
        install_with_entry(root.path(), &old.models()[2]);
        let new = relisted(&old, "voice-one", |model| {
            model["license"] = "OpenRAIL-M".into();
            model["files"][0]["size_bytes"] = 9u64.into();
        });
        let views = list_models_at(root.path(), &new, 0).expect("views");
        let voice = views.iter().find(|v| v.id == "voice-one").expect("voice");
        assert_eq!(
            (voice.size_bytes, voice.license.as_str(), voice.in_catalog),
            (1, "OpenRAIL-M", true)
        );
        assert_eq!(voice.state, ModelState::Ready);
    }

    #[test]
    fn the_first_download_of_each_kind_is_activated_without_touching_the_other() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = manifest_with_voices();
        let store = ModelStore::new(root.path());
        let download = |name: &str| {
            install_test_model(root.path(), name);
            download_and_activate(&store, &manifest, &id(name), |_, _| Ok(())).expect("download");
            marked(root.path(), &manifest).0
        };
        assert_eq!(download("small-lite"), ["small-lite"]);
        assert_eq!(download("voice-one"), ["small-lite", "voice-one"]);
        assert_eq!(download("voice-two"), ["small-lite", "voice-one"]);
        assert_eq!(download("small-standard"), ["small-lite", "voice-one"]);
    }

    #[test]
    fn views_and_previews_say_what_kind_of_model_it_is() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = manifest_with_voices();
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        let kinds: Vec<_> = views
            .iter()
            .map(|view| serde_json::to_value(view).expect("json")["kind"].clone())
            .collect();
        assert_eq!(kinds, ["stt", "stt", "tts", "tts"]);
        for (entry, kind) in [
            (&manifest.models()[0], "stt"),
            (&manifest.models()[2], "tts"),
        ] {
            let preview = serde_json::to_value(hf_preview(entry).expect("preview")).expect("json");
            assert_eq!(preview["kind"], kind);
            assert_eq!(preview["model"]["kind"], kind);
        }
    }

    #[test]
    fn each_comparison_takes_installed_models_of_its_own_kind_only() {
        let root = tempfile::tempdir().expect("temp dir");
        install_test_model(root.path(), "small-lite");
        install_test_model(root.path(), "voice-one");
        let state = ModelsState {
            root: root.path().to_path_buf(),
            catalog: Arc::new(Mutex::new(manifest_with_voices())),
            downloads: Arc::new(DownloadSlot {
                cancellation: Mutex::new(None),
            }),
            pending: Arc::default(),
        };
        assert_eq!(
            state.installed_ids(&["small-lite".into()]).expect("stt"),
            ["small-lite"]
        );
        assert_eq!(
            state
                .installed_ids(&["small-lite".into(), "voice-one".into()])
                .expect_err("a voice can't transcribe")
                .kind,
            ErrorKind::NotInstalled
        );
        assert_eq!(
            state.installed_tts_ids(&["voice-one".into()]).expect("tts"),
            ["voice-one"]
        );
        // A repeated id would run, and keep a sample, twice.
        let twice = |id: &str| [id.to_owned(), id.to_owned()];
        assert_eq!(
            state.installed_ids(&twice("small-lite")).expect("stt"),
            ["small-lite"]
        );
        assert_eq!(
            state.installed_tts_ids(&twice("voice-one")).expect("tts"),
            ["voice-one"]
        );
        for (wrong, kind) in [
            ("small-lite", ErrorKind::NotInstalled),
            ("voice-two", ErrorKind::NotInstalled),
            ("../x", ErrorKind::UnknownModel),
        ] {
            assert_eq!(
                state
                    .installed_tts_ids(&["voice-one".into(), wrong.into()])
                    .expect_err("not an installed voice")
                    .kind,
                kind,
                "{wrong}"
            );
        }
    }

    #[test]
    fn only_a_downloaded_voice_lists_its_speakers() {
        let root = tempfile::tempdir().expect("temp dir");
        let mut state = ModelsState::new(root.path().to_path_buf()).expect("state");
        state.catalog = Arc::new(Mutex::new(manifest_with_voices()));
        install_test_model(root.path(), "small-lite");
        install_test_model(root.path(), "voice-one");
        // One byte is no model file, so nothing is known about its speakers.
        assert_eq!(state.voice_speakers("voice-one").expect("voice"), []);
        for (wrong, kind) in [
            ("small-lite", ErrorKind::NotInstalled),
            ("voice-two", ErrorKind::NotInstalled),
            ("../x", ErrorKind::UnknownModel),
            ("", ErrorKind::UnknownModel),
        ] {
            let error = state.voice_speakers(wrong).expect_err("not a voice here");
            assert_eq!(error.kind, kind, "{wrong}");
        }
    }

    #[test]
    fn speakers_match_the_shared_json_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/tts-speakers.json"))
                .expect("valid fixture");
        let speakers = [
            SpeakerInfo {
                id: 0,
                name: "Heart".into(),
                detail: Some("US F".into()),
                language: Some("en".into()),
            },
            SpeakerInfo {
                id: 1,
                name: "Voice 2".into(),
                detail: None,
                language: None,
            },
        ];
        assert_eq!(serde_json::to_value(speakers).expect("json"), fixture);
    }

    #[test]
    fn voice_settings_match_the_shared_json_fixture_and_survive_a_save() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/tts-settings.json"))
                .expect("valid fixture");
        let settings: TtsSettings =
            serde_json::from_value(fixture.clone()).expect("what the UI sends");
        assert_eq!(settings.speaker_for("supertonic-tts-int8"), 3);
        let root = tempfile::tempdir().expect("temp dir");
        let store = TtsSettingsStore::new(root.path());
        assert_eq!(store.load(), TtsSettings::default());
        store.save(&settings).expect("save");
        assert_eq!(
            serde_json::to_value(store.load()).expect("what the UI gets"),
            fixture
        );
    }

    #[test]
    fn voice_setting_changes_match_the_shared_json_fixture() {
        let patches: Vec<TtsSettingsPatch> =
            serde_json::from_str(include_str!("../../fixtures/tts-settings-patches.json"))
                .expect("what the UI sends");
        let root = tempfile::tempdir().expect("temp dir");
        let store = TtsSettingsStore::new(root.path());
        for patch in &patches {
            store.update(patch).expect("update");
        }
        assert_eq!(
            store.load(),
            TtsSettings {
                speed: 1.25,
                clean_markdown: false,
                speakers: [("supertonic-tts-int8".to_owned(), 3)].into(),
            }
        );
        assert!(serde_json::from_str::<TtsSettingsPatch>(r#"{"sped":1}"#).is_err());
    }

    #[test]
    fn parses_linux_meminfo_in_kib_with_bounds() {
        let both = "MemTotal: 1234 kB\nMemFree: 1 kB\nMemAvailable: 1000 kB\n";
        assert_eq!(meminfo_bytes(both, "MemTotal"), Some(1_263_616));
        assert_eq!(meminfo_bytes(both, "MemAvailable"), Some(1_024_000));
        assert_eq!(meminfo_bytes("MemTotal: 1234 kB\n", "MemAvailable"), None);
        assert_eq!(
            meminfo_bytes("MemAvailable: 1000 MB\n", "MemAvailable"),
            None
        );
        assert_eq!(meminfo_bytes("MemAvailable: 0 kB\n", "MemAvailable"), None);
        assert_eq!(meminfo_bytes("MemAvailableX: 1 kB\n", "MemAvailable"), None);
        assert_eq!(meminfo_bytes("MemTotal: 0 kB\n", "MemTotal"), None);
        assert_eq!(
            meminfo_bytes("MemTotal: 18446744073709551615 kB\n", "MemTotal"),
            None
        );
        assert_eq!(meminfo_bytes("MemFree: 1234 kB\n", "MemTotal"), None);
        assert_eq!(meminfo_bytes(&"x".repeat(65_537), "MemTotal"), None);
    }

    #[test]
    fn error_mapping_covers_core_errors() {
        let cases = [
            (CoreError::ChecksumMismatch, ErrorKind::Checksum),
            (CoreError::Cancelled, ErrorKind::Cancelled),
            (CoreError::Http("offline".into()), ErrorKind::Network),
            (CoreError::TooLarge { limit: 3 }, ErrorKind::Network),
            (
                CoreError::ModelNotInstalled("x".into()),
                ErrorKind::NotInstalled,
            ),
            (CoreError::UnknownModel("x".into()), ErrorKind::UnknownModel),
            (
                CoreError::InvalidManifest("bad".into()),
                ErrorKind::Internal,
            ),
            (
                CoreError::Io(std::io::Error::other("disk")),
                ErrorKind::Internal,
            ),
            (
                CoreError::Io(std::io::Error::new(std::io::ErrorKind::StorageFull, "full")),
                ErrorKind::Storage,
            ),
            (
                CoreError::Truncated {
                    expected: 2,
                    actual: 1,
                },
                ErrorKind::Network,
            ),
            (CoreError::InvalidAudio, ErrorKind::Internal),
            (CoreError::NoSpeech, ErrorKind::Internal),
            (
                CoreError::InvalidProfiles("bad".into()),
                ErrorKind::Internal,
            ),
            (
                CoreError::Transcription("engine".into()),
                ErrorKind::Internal,
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(api_error(error).kind, expected);
        }
    }

    #[test]
    fn download_lease_rejects_overlap_and_frees_after_drop() {
        let slot = Arc::new(DownloadSlot {
            cancellation: Mutex::new(None),
        });
        let lease = DownloadLease::acquire(slot.clone()).expect("lease");
        assert!(
            matches!(DownloadLease::acquire(slot.clone()), Err(error) if error.kind == ErrorKind::Busy)
        );
        drop(lease);
        assert!(DownloadLease::acquire(slot).is_ok());
    }

    #[test]
    fn bundled_model_views_match_the_shared_json_fixture() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = ModelManifest::bundled().expect("bundled manifest");
        let actual = list_models_at(root.path(), &manifest, 0).expect("model views");
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/model-view.json"))
                .expect("valid fixture");
        assert_eq!(
            serde_json::to_value(actual).expect("serialize views"),
            expected
        );
        assert_eq!(
            serde_json::to_value(ApiError {
                kind: ErrorKind::Checksum,
                message: "checksum mismatch".into()
            })
            .expect("serialize error"),
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../fixtures/api-error.json"
            ))
            .expect("error fixture")
        );
        assert_eq!(
            serde_json::to_value(DownloadProgress {
                id: "moonshine-tiny-en-v2".into(),
                done_bytes: 30,
                total_bytes: 100
            })
            .expect("serialize progress"),
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../fixtures/download-progress.json"
            ))
            .expect("progress fixture")
        );
    }

    #[test]
    fn path_like_and_unknown_ids_are_rejected_before_store_access() {
        let manifest = ModelManifest::bundled().expect("bundled manifest");
        assert_eq!(
            known_id(&manifest, "../x").expect_err("path invalid").kind,
            ErrorKind::UnknownModel
        );
        assert_eq!(
            known_id(&manifest, "missing-model")
                .expect_err("unknown")
                .kind,
            ErrorKind::UnknownModel
        );
    }

    #[test]
    fn model_views_cover_not_downloaded_ready_active_and_recommendation() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let views = list_models_at(root.path(), &manifest, 0).expect("empty models");
        assert_eq!(views[0].state, ModelState::NotDownloaded);
        assert!(views[1].recommended);
        install_test_model(root.path(), "small-standard");
        let views = list_models_at(root.path(), &manifest, 0).expect("one installed model");
        assert_eq!(views[0].state, ModelState::Ready);
        let id = ModelId::try_from("small-standard".to_owned()).expect("valid id");
        let store = ModelStore::new(root.path());
        store.activate(&manifest, &id).expect("activate test model");
        let views = list_models_at(root.path(), &manifest, 0).expect("active model");
        assert_eq!(views[0].state, ModelState::Active);
    }

    #[test]
    fn the_list_name_reaches_the_view_only_when_given() {
        let root = tempfile::tempdir().expect("temp dir");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&small_manifest().to_json().expect("json")).expect("value");
        manifest["models"][0]["name"] = serde_json::json!("Fetched");
        let manifest = ModelManifest::parse(&manifest.to_string()).expect("named manifest");
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        assert_eq!(
            serde_json::to_value(&views[0]).expect("json")["name"],
            "Fetched"
        );
        assert!(serde_json::to_value(&views[1])
            .expect("json")
            .get("name")
            .is_none());
    }

    #[test]
    fn a_measured_model_shows_its_time_and_beats_the_ram_guess() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        assert!(views[1].recommended, "RAM rule: lite");
        assert_eq!(views[0].measured_ms, None);
        wispr_core::compare::record(
            root.path(),
            &[wispr_core::compare::Measurement {
                id: "small-standard".into(),
                load_ms: 700,
                transcribe_ms: 900,
                peak_bytes: Some(1),
                audio_ms: 3000,
                date: 1,
            }],
            &[],
        )
        .expect("record");
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        assert_eq!(views[0].measured_ms, Some(900));
        assert_eq!(views[0].peak_bytes, Some(1));
        assert_eq!(views[1].peak_bytes, None);
        assert!(views[0].recommended && !views[1].recommended);
        assert_eq!(
            serde_json::to_value(&views[0]).expect("json")["measuredMs"],
            900
        );
        assert!(serde_json::to_value(&views[1])
            .expect("json")
            .get("measuredMs")
            .is_none());
        assert_eq!(
            serde_json::to_value(&views[0]).expect("json")["peakBytes"],
            1
        );
        assert!(serde_json::to_value(&views[1])
            .expect("json")
            .get("peakBytes")
            .is_none());
    }

    #[test]
    fn a_measured_voice_shows_its_own_numbers_and_beats_the_ram_guess() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = manifest_with_voices();
        let measured = |id: &str| wispr_core::tts_compare::TtsMeasurement {
            id: id.into(),
            load_ms: 700,
            ttfa_ms: 230,
            synth_ms: 1_200,
            audio_ms: 15_000,
            peak_bytes: Some(9),
            date: 1,
        };
        // A stray number for a speech-to-text model must not reach it.
        wispr_core::tts_compare::record(
            root.path(),
            &[measured("voice-two"), measured("small-standard")],
            &[],
        )
        .expect("record");
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        let json = |id: &str| {
            let view = views.iter().find(|view| view.id == id).expect("listed");
            serde_json::to_value(view).expect("json")
        };
        let voice = json("voice-two");
        assert_eq!(
            [
                &voice["measuredMs"],
                &voice["measuredAudioMs"],
                &voice["measuredTtfaMs"],
                &voice["peakBytes"]
            ],
            [1_200, 15_000, 230, 9]
        );
        for id in ["small-standard", "voice-one"] {
            for key in [
                "measuredMs",
                "measuredAudioMs",
                "measuredTtfaMs",
                "peakBytes",
            ] {
                assert!(json(id).get(key).is_none(), "{id} {key}");
            }
        }
        assert_eq!(
            marked(root.path(), &manifest).1,
            ["small-lite", "voice-two"]
        );
    }

    #[test]
    fn first_successful_download_activates_but_later_download_preserves_active() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        install_test_model(root.path(), "small-standard");
        install_test_model(root.path(), "small-lite");
        let store = ModelStore::new(root.path());
        let standard = ModelId::try_from("small-standard".to_owned()).expect("valid id");
        let lite = ModelId::try_from("small-lite".to_owned()).expect("valid id");
        download_and_activate(&store, &manifest, &standard, |_, _| Ok(()))
            .expect("first activation");
        assert_eq!(
            store.active(&manifest).map(|entry| entry.id().clone()),
            Some(standard.clone())
        );
        store.activate(&manifest, &lite).expect("user selects lite");
        download_and_activate(&store, &manifest, &standard, |_, _| Ok(()))
            .expect("preserve current activation");
        assert_eq!(
            store.active(&manifest).map(|entry| entry.id().clone()),
            Some(lite)
        );
    }

    #[test]
    fn failed_injected_download_does_not_activate_a_model() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let store = ModelStore::new(root.path());
        let id = ModelId::try_from("small-standard".to_owned()).expect("valid id");
        let result =
            download_and_activate(&store, &manifest, &id, |_, _| Err(CoreError::Cancelled));
        assert!(matches!(result, Err(CoreError::Cancelled)));
        assert!(store.active(&manifest).is_none());
    }

    #[test]
    fn active_model_delete_clears_active_and_unknown_ids_never_form_paths() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        install_test_model(root.path(), "small-standard");
        let id = ModelId::try_from("small-standard".to_owned()).expect("valid id");
        let store = ModelStore::new(root.path());
        store.activate(&manifest, &id).expect("activate");
        store.delete(&manifest, &id).expect("delete active model");
        assert!(store.active(&manifest).is_none());
        assert!(store.installed(&manifest).is_empty());
        assert_eq!(
            known_id(&manifest, "../x").expect_err("reject path").kind,
            ErrorKind::UnknownModel
        );
    }

    fn list_with(revision: u32, ids: &[&str]) -> String {
        let mut value: serde_json::Value =
            serde_json::from_str(&small_manifest().to_json().expect("json")).expect("value");
        value["revision"] = revision.into();
        value["models"]
            .as_array_mut()
            .expect("models")
            .retain(|model| ids.contains(&model["id"].as_str().expect("id")));
        value.to_string()
    }

    #[test]
    fn refresh_uses_a_newer_list_and_keeps_the_last_good_one_on_any_error() {
        let root = tempfile::tempdir().expect("temp dir");
        let catalog = Mutex::new(small_manifest());
        let cache = root.path().join(CATALOG_FILE);
        refresh_catalog_at(&catalog, &cache, || Ok(list_with(3, &["small-lite"])))
            .expect("newer list");
        let ids = |catalog: &Mutex<ModelManifest>| {
            lock(catalog)
                .models()
                .iter()
                .map(|entry| entry.id().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&catalog), ["small-lite"]);
        let offline =
            refresh_catalog_at(&catalog, &cache, || Err(CoreError::Http("offline".into())));
        assert_eq!(
            api_error(offline.expect_err("offline")).kind,
            ErrorKind::Network
        );
        assert!(refresh_catalog_at(&catalog, &cache, || Ok("{".into())).is_err());
        refresh_catalog_at(&catalog, &cache, || Ok(list_with(2, &["small-standard"])))
            .expect("older list is no error");
        assert_eq!(ids(&catalog), ["small-lite"], "the last good list stays");
        assert_eq!(lock(&catalog).revision(), 3);
    }

    #[test]
    fn a_downloaded_model_the_list_dropped_stays_listed_usable_and_deletable() {
        let root = tempfile::tempdir().expect("temp dir");
        let old = small_manifest();
        install_test_model(root.path(), "small-standard");
        std::fs::write(
            root.path()
                .join("models/small-standard")
                .join(wispr_core::store::ENTRY_FILE),
            old.models()[0].to_json().expect("entry"),
        )
        .expect("saved entry");
        let new = ModelManifest::parse(&list_with(2, &["small-lite"])).expect("new list");
        let store = ModelStore::new(root.path());
        let id = installed_or_listed_id(&store, &new, "small-standard").expect("still known");
        store.activate(&new, &id).expect("activate");
        let views = list_models_at(root.path(), &new, 0).expect("views");
        let dropped = views
            .iter()
            .find(|view| view.id == "small-standard")
            .expect("still shown");
        assert_eq!(
            (dropped.state.clone(), dropped.in_catalog),
            (ModelState::Active, false)
        );
        assert!(views
            .iter()
            .any(|view| view.id == "small-lite" && view.in_catalog));
        store.delete(&new, &id).expect("delete");
        assert!(list_models_at(root.path(), &new, 0)
            .expect("views")
            .iter()
            .all(|view| view.id != "small-standard"));
        assert_eq!(
            installed_or_listed_id(&store, &new, "small-standard")
                .expect_err("gone")
                .kind,
            ErrorKind::UnknownModel
        );
    }

    #[test]
    fn busy_slot_guard_is_released_during_unwind() {
        let slot = Arc::new(DownloadSlot {
            cancellation: Mutex::new(None),
        });
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe({
            let slot = slot.clone();
            move || {
                let _lease = DownloadLease::acquire(slot).expect("lease");
                panic!("simulated worker panic");
            }
        }));
        assert!(DownloadLease::acquire(slot).is_ok());
    }

    fn hf_entry(bytes: &[u8]) -> ModelEntry {
        let size = u64::try_from(bytes.len()).expect("size");
        let digest = huggingface::verify_prefetched(bytes, size).expect("sha256");
        let files = ["model.onnx", "tokens.txt"].map(|name| serde_json::json!({"name": name,
            "url": format!("https://huggingface.co/o/user-model/resolve/0123456789abcdef0123456789abcdef01234567/{name}"),
            "sha256": digest, "size_bytes": bytes.len()}));
        ModelEntry::parse(&serde_json::json!({
            "id": "hf-user-model", "tier": "standard", "status": "testing", "name": "user-model",
            "languages": ["und"], "license": "unknown", "attribution": "o/user-model on Hugging Face",
            "recommend_min_ram_bytes": null,
            "engine": {"type":"nemo-ctc", "model":"model.onnx", "tokens":"tokens.txt"},
            "files": files
        }).to_string()).expect("user entry")
    }

    /// `hf_entry` from another owner's repo of the same name, so with the same id.
    fn other_hf_entry() -> ModelEntry {
        let json = hf_entry(b"data").to_json().expect("json");
        ModelEntry::parse(&json.replace("o/user-model", "p/user-model")).expect("other entry")
    }

    fn preview_id(checked: &HfCheck) -> String {
        let json = serde_json::to_value(checked).expect("json");
        json["preview"]["model"]["id"]
            .as_str()
            .expect("a preview")
            .to_owned()
    }

    #[test]
    fn two_overlapping_checks_never_get_one_id() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let catalog = Mutex::new(manifest.clone());
        let pending = Mutex::new(HashMap::new());
        let mut fast = None;
        // The slow check has started when the fast one runs from start to end.
        let slow = check_hf_model_at(root.path(), &catalog, &pending, "o/user-model", |_, _| {
            fast = Some(
                check_hf_model_at(root.path(), &catalog, &pending, "p/user-model", |_, _| {
                    Ok(other_hf_entry())
                })
                .expect("fast check"),
            );
            Ok(hf_entry(b"data"))
        })
        .expect("slow check");
        let fast = preview_id(&fast.expect("fast check"));
        let slow = preview_id(&slow);
        assert_eq!(lock(&pending).len(), 2, "neither overwrote the other");
        for (id, owner) in [(fast, "p"), (slow, "o")] {
            let entry = requested_entry(&manifest, &pending, &id, false).expect("pending entry");
            assert_eq!(entry.id().as_str(), id);
            let repo = format!("https://huggingface.co/{owner}/user-model/");
            assert!(entry.files()[0].url().as_str().starts_with(&repo), "{id}");
        }
    }

    /// `small_manifest`, newer, with one more model that has the id of `hf_entry`.
    fn list_with_the_id_of_hf_entry() -> String {
        let mut list: serde_json::Value =
            serde_json::from_str(&small_manifest().to_json().expect("json")).expect("value");
        list["revision"] = 9.into();
        let models = list["models"].as_array_mut().expect("models");
        let mut taken = models[1].clone();
        taken["id"] = "hf-user-model".into();
        taken["recommend_min_ram_bytes"] = serde_json::Value::Null;
        models.push(taken);
        list.to_string()
    }

    #[test]
    fn a_list_refreshed_during_a_check_keeps_its_ids() {
        let root = tempfile::tempdir().expect("temp dir");
        let cache = root.path().join(CATALOG_FILE);
        let catalog = Mutex::new(small_manifest());
        let pending = Mutex::new(HashMap::new());
        let checked = check_hf_model_at(root.path(), &catalog, &pending, "o/user-model", |_, _| {
            refresh_catalog_at(&catalog, &cache, || Ok(list_with_the_id_of_hf_entry()))
                .expect("refresh");
            Ok(hf_entry(b"data"))
        })
        .expect("check");
        let id = preview_id(&checked);
        assert_eq!(id, "hf-user-model-2");
        let live = lock(&catalog).clone();
        let previewed = requested_entry(&live, &pending, &id, false).expect("previewed");
        assert_eq!(previewed.files(), hf_entry(b"data").files());
        let listed = requested_entry(&live, &pending, "hf-user-model", true).expect("listed");
        assert_eq!(Some(&listed), live.models().last());
    }

    #[test]
    fn after_a_late_refresh_the_listed_and_the_previewed_model_stay_apart() {
        let root = tempfile::tempdir().expect("temp dir");
        let cache = root.path().join(CATALOG_FILE);
        let catalog = Mutex::new(small_manifest());
        let pending = Mutex::new(HashMap::new());
        let checked = check_hf_model_at(root.path(), &catalog, &pending, "o/user-model", |_, _| {
            Ok(hf_entry(b"data"))
        })
        .expect("check");
        refresh_catalog_at(&catalog, &cache, || Ok(list_with_the_id_of_hf_entry()))
            .expect("refresh");
        let live = lock(&catalog).clone();
        assert_eq!(live.models().len(), 3, "the list has the id too");
        let id = preview_id(&checked);
        let previewed = requested_entry(&live, &pending, &id, false).expect("previewed");
        assert_eq!(previewed, hf_entry(b"data"));
        let listed = requested_entry(&live, &pending, &id, true).expect("listed");
        assert_eq!(Some(&listed), live.models().last());
    }

    #[test]
    fn a_requested_model_is_never_looked_up_in_the_other_place() {
        let manifest = small_manifest();
        let entry = hf_entry(b"data");
        let pending = Mutex::new(HashMap::from([(entry.id().clone(), entry)]));
        for (id, in_catalog) in [("hf-user-model", true), ("small-lite", false)] {
            let missing = requested_entry(&manifest, &pending, id, in_catalog);
            assert_eq!(missing.expect_err(id).kind, ErrorKind::UnknownModel, "{id}");
        }
    }

    #[test]
    fn overlapping_checks_of_one_model_keep_one_entry() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let catalog = Mutex::new(manifest.clone());
        let pending = Mutex::new(HashMap::new());
        let slow = check_hf_model_at(root.path(), &catalog, &pending, "x", |_, _| {
            check_hf_model_at(root.path(), &catalog, &pending, "x", |_, _| {
                Ok(hf_entry(b"data"))
            })
            .expect("fast check");
            Ok(hf_entry(b"data"))
        })
        .expect("slow check");
        assert_eq!(preview_id(&slow), "hf-user-model");
        assert_eq!(lock(&pending).len(), 1);
    }

    #[test]
    fn a_model_installed_while_it_is_checked_again_is_already_added() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let catalog = Mutex::new(manifest.clone());
        let pending = Mutex::new(HashMap::new());
        let store = ModelStore::new(root.path());
        let entry = hf_entry(b"data");
        let checked = check_hf_model_at(root.path(), &catalog, &pending, "x", |_, _| {
            download_entry_and_activate(
                &store,
                &manifest,
                &pending,
                &entry,
                |entry, models_dir| {
                    download::download_with_opener(
                        entry,
                        models_dir,
                        &mut |_, _| {},
                        &|| false,
                        |_| Ok((Box::new(&b"data"[..]) as Box<dyn std::io::Read>, Some(4))),
                    )
                },
            )
            .expect("download");
            Ok(hf_entry(b"data"))
        })
        .expect("check");
        let json = serde_json::to_value(&checked).expect("json");
        assert_eq!(json["problem"], "alreadyAdded");
        assert!(lock(&pending).is_empty());
    }

    #[test]
    fn a_checked_model_downloads_through_the_download_path_and_is_a_user_model() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let catalog = Mutex::new(manifest.clone());
        let pending = Mutex::new(HashMap::new());
        let checked = check_hf_model_at(
            root.path(),
            &catalog,
            &pending,
            "o/user-model",
            |link, installed| {
                assert_eq!(link, "o/user-model");
                assert_eq!(installed, []);
                Ok(hf_entry(b"data"))
            },
        )
        .expect("check");
        let json = serde_json::to_value(&checked).expect("json");
        assert_eq!(json["preview"]["model"]["id"], "hf-user-model");
        assert_eq!(json["preview"]["model"]["inCatalog"], false);
        assert_eq!(json["preview"]["model"]["state"], "notDownloaded");
        assert_eq!(json["preview"]["model"]["name"], "user-model");
        assert_eq!(json["preview"]["model"]["sizeBytes"], 8);
        assert_eq!(json["preview"]["repo"], "o/user-model");
        assert_eq!(json["preview"]["engine"], "nemo-ctc");
        assert_eq!(
            json["preview"]["files"],
            serde_json::json!([{"name":"model.onnx","sizeBytes":4},{"name":"tokens.txt","sizeBytes":4}])
        );

        let entry =
            requested_entry(&manifest, &pending, "hf-user-model", false).expect("pending entry");
        let store = ModelStore::new(root.path());
        download_entry_and_activate(&store, &manifest, &pending, &entry, |entry, models_dir| {
            download::download_with_opener(entry, models_dir, &mut |_, _| {}, &|| false, |_| {
                Ok((Box::new(std::io::Cursor::new(b"data".to_vec())), Some(4)))
            })
        })
        .expect("download");
        assert!(
            lock(&pending).is_empty(),
            "a downloaded entry is no longer pending"
        );
        let views = list_models_at(root.path(), &manifest, 0).expect("views");
        let user = views
            .iter()
            .find(|view| view.id == "hf-user-model")
            .expect("listed");
        assert_eq!(
            (user.state.clone(), user.in_catalog),
            (ModelState::Active, false)
        );
        // Compare runs any installed model, listed or not.
        let state = ModelsState {
            root: root.path().to_path_buf(),
            catalog: Arc::new(Mutex::new(manifest.clone())),
            downloads: Arc::new(DownloadSlot {
                cancellation: Mutex::new(None),
            }),
            pending: Arc::new(pending),
        };
        assert_eq!(
            state
                .installed_ids(&["hf-user-model".into()])
                .expect("compare ids"),
            ["hf-user-model"]
        );
        let again = check_hf_model_at(
            root.path(),
            &state.catalog,
            &state.pending,
            "o/user-model",
            |_, installed| {
                assert!(installed.contains(&entry));
                Err(Problem::AlreadyAdded)
            },
        )
        .expect("check");
        assert_eq!(
            serde_json::to_value(again).expect("json"),
            serde_json::json!({"problem":"alreadyAdded"})
        );
    }

    #[test]
    fn a_refused_link_keeps_nothing_and_unknown_ids_stay_unknown() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        let catalog = Mutex::new(manifest.clone());
        let pending = Mutex::new(HashMap::new());
        let refused = check_hf_model_at(root.path(), &catalog, &pending, "x", |_, _| {
            Err(Problem::MoonshineV1)
        })
        .expect("check");
        assert_eq!(
            refused,
            HfCheck::Refused {
                problem: "moonshineV1"
            }
        );
        assert!(lock(&pending).is_empty());
        assert_eq!(
            requested_entry(&manifest, &pending, "hf-user-model", false)
                .expect_err("not checked")
                .kind,
            ErrorKind::UnknownModel
        );
        assert_eq!(
            requested_entry(&manifest, &pending, "small-lite", true)
                .expect("listed")
                .id()
                .as_str(),
            "small-lite"
        );
    }
}
