use serde::Serialize;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use wispr_core::download;
use wispr_core::manifest::{ModelEntry, ModelId, ModelManifest, Tier};
use wispr_core::store::ModelStore;
use wispr_core::{CoreError, Result as CoreResult};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    id: String,
    tier: Tier,
    languages: Vec<String>,
    license: String,
    attribution: String,
    size_bytes: u64,
    state: ModelState,
    recommended: bool,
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
pub struct ApiError {
    kind: ErrorKind,
    /// For logs and details; the UI has its own words for each kind.
    message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ErrorKind {
    Network,
    Checksum,
    Storage,
    Cancelled,
    Busy,
    ModelInUse,
    NotInstalled,
    UnknownModel,
    Internal,
}

type ApiResult<T> = std::result::Result<T, ApiError>;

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
    manifest: ModelManifest,
    downloads: Arc<DownloadSlot>,
}

impl ModelsState {
    pub fn new(root: PathBuf) -> CoreResult<Self> {
        Ok(Self {
            root,
            manifest: ModelManifest::bundled()?,
            downloads: Arc::new(DownloadSlot {
                cancellation: Mutex::new(None),
            }),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn parse_mem_total(meminfo: &str) -> Option<u64> {
    if meminfo.len() > 64 * 1024 {
        return None;
    }
    let line = meminfo.lines().find(|line| line.starts_with("MemTotal:"))?;
    let mut parts = line.split_ascii_whitespace();
    if parts.next()? != "MemTotal:" {
        return None;
    }
    let kib = parts.next()?.parse::<u64>().ok()?;
    if parts.next()? != "kB" || parts.next().is_some() || kib == 0 {
        return None;
    }
    kib.checked_mul(1024)
}

fn total_ram_bytes() -> u64 {
    let meminfo = std::fs::File::open("/proc/meminfo").and_then(|file| {
        let mut text = String::with_capacity(64 * 1024);
        file.take(64 * 1024 + 1).read_to_string(&mut text)?;
        Ok(text)
    });
    match meminfo.ok().and_then(|text| parse_mem_total(&text)) {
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
        CoreError::ModelInUse(_) => ErrorKind::ModelInUse,
        CoreError::UnknownModel(_) => ErrorKind::UnknownModel,
        // Listed one by one so that a new core error has to be mapped here.
        CoreError::Io(_)
        | CoreError::InvalidManifest(_)
        | CoreError::InvalidAudio
        | CoreError::NoSpeech
        | CoreError::Transcription(_) => ErrorKind::Internal,
    };
    ApiError {
        kind,
        message: error.to_string(),
    }
}

/// Runs disk and network work on its own thread, so the UI never waits for it.
async fn blocking<T: Send + 'static>(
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

fn list_models_at(
    root: &std::path::Path,
    manifest: &ModelManifest,
    ram: u64,
) -> CoreResult<Vec<ModelView>> {
    let store = ModelStore::new(root);
    let active = store.active(manifest).map(|entry| entry.id().as_str());
    let recommended = manifest.recommend(ram).map(ModelEntry::id);
    manifest
        .models()
        .iter()
        .map(|entry| {
            let state = if active == Some(entry.id().as_str()) {
                ModelState::Active
            } else if store.is_installed(entry) {
                ModelState::Ready
            } else {
                ModelState::NotDownloaded
            };
            Ok(ModelView {
                id: entry.id().to_string(),
                tier: entry.tier(),
                languages: entry.languages().to_vec(),
                license: entry.license().to_owned(),
                attribution: entry.attribution().to_owned(),
                size_bytes: size_bytes(entry).ok_or(CoreError::TooLarge { limit: u64::MAX })?,
                state,
                recommended: Some(entry.id()) == recommended,
            })
        })
        .collect()
}

fn activate_if_none(store: &ModelStore, manifest: &ModelManifest, id: &ModelId) -> CoreResult<()> {
    if store.active(manifest).is_none() {
        store.activate(manifest, id)?;
    }
    Ok(())
}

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
    download(entry, &store.models_dir())?;
    activate_if_none(store, manifest, id)
}

#[tauri::command]
pub async fn list_models(state: State<'_, ModelsState>) -> ApiResult<Vec<ModelView>> {
    let (root, manifest) = (state.root.clone(), state.manifest.clone());
    blocking(move || list_models_at(&root, &manifest, total_ram_bytes())).await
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
#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    state: State<'_, ModelsState>,
    id: String,
) -> ApiResult<()> {
    let id = known_id(&state.manifest, &id)?;
    let (store, manifest) = (ModelStore::new(&state.root), state.manifest.clone());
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
        download_and_activate(&store, &manifest, &id, |entry, models_dir| {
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
    let id = known_id(&state.manifest, &id)?;
    let (store, manifest) = (ModelStore::new(&state.root), state.manifest.clone());
    blocking(move || store.activate(&manifest, &id)).await
}

#[tauri::command]
pub async fn delete_model(state: State<'_, ModelsState>, id: String) -> ApiResult<()> {
    let id = known_id(&state.manifest, &id)?;
    let (store, manifest) = (ModelStore::new(&state.root), state.manifest.clone());
    blocking(move || store.delete(&manifest, &id)).await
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

    #[test]
    fn parses_linux_meminfo_in_kib_with_bounds() {
        assert_eq!(parse_mem_total("MemTotal: 1234 kB\n"), Some(1_263_616));
        assert_eq!(parse_mem_total("MemTotal: 0 kB\n"), None);
        assert_eq!(parse_mem_total("MemTotal: 18446744073709551615 kB\n"), None);
        assert_eq!(parse_mem_total("MemFree: 1234 kB\n"), None);
        assert_eq!(parse_mem_total(&"x".repeat(65_537)), None);
    }

    #[test]
    fn error_mapping_covers_core_errors() {
        let cases = [
            (CoreError::ChecksumMismatch, ErrorKind::Checksum),
            (CoreError::Cancelled, ErrorKind::Cancelled),
            (CoreError::Http("offline".into()), ErrorKind::Network),
            (CoreError::TooLarge { limit: 3 }, ErrorKind::Network),
            (CoreError::ModelInUse("x".into()), ErrorKind::ModelInUse),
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
            store.active(&manifest).map(|entry| entry.id()),
            Some(&standard)
        );
        store.activate(&manifest, &lite).expect("user selects lite");
        download_and_activate(&store, &manifest, &standard, |_, _| Ok(()))
            .expect("preserve current activation");
        assert_eq!(store.active(&manifest).map(|entry| entry.id()), Some(&lite));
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
    fn active_model_delete_is_reported_and_unknown_ids_never_form_paths() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = small_manifest();
        install_test_model(root.path(), "small-standard");
        let id = ModelId::try_from("small-standard".to_owned()).expect("valid id");
        let store = ModelStore::new(root.path());
        store.activate(&manifest, &id).expect("activate");
        assert_eq!(
            store
                .delete(&manifest, &id)
                .expect_err("active model cannot be deleted")
                .to_string(),
            "model small-standard is active and cannot be deleted"
        );
        assert_eq!(
            known_id(&manifest, "../x").expect_err("reject path").kind,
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
}
