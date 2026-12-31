use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use wispr_core::manifest::{ModelId, ModelManifest};
use wispr_core::{CoreError, Result};

fn manifest(ids: &[&str]) -> ModelManifest {
    let models = ids
        .iter()
        .enumerate()
        .map(|(index, id)| serde_json::json!({
            "id": id, "tier": "lite", "languages": ["en"], "license": "test", "attribution": "test",
            "recommend_min_ram_bytes": index as u64,
            "engine": {"type":"moonshine-v2", "encoder":"model.bin", "merged_decoder":"model.bin", "tokens":"model.bin"},
            "files": [{"name":"model.bin", "url":"https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/model.bin", "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":4}]
        }))
        .collect::<Vec<_>>();
    ModelManifest::parse(&serde_json::json!({"version":1,"models":models}).to_string())
        .expect("manifest")
}

fn model_id(id: &str) -> ModelId {
    ModelId::try_from(id.to_owned()).expect("valid model id")
}

fn install_model(root: &std::path::Path, id: &str) {
    let path = root.join("models").join(id);
    fs::create_dir_all(&path).expect("model directory");
    fs::write(path.join("model.bin"), b"data").expect("model file");
}

#[test]
fn lists_installed_manifest_entries_and_ignores_partial_old_and_unknown() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["first", "second"]);
    install_model(root.path(), "first");
    install_model(root.path(), "second");
    install_model(root.path(), "second.partial");
    install_model(root.path(), "second.old");
    install_model(root.path(), "removed");
    fs::write(root.path().join("models/second/model.bin"), b"bad").expect("wrong size");
    let store = wispr_core::store::ModelStore::new(root.path());
    assert_eq!(store.installed(&manifest), vec![model_id("first")]);
    assert_eq!(store.bytes_used().expect("storage"), 4 + 3 + 4 + 4 + 4);
}

#[test]
fn activation_requires_installed_manifest_model_and_delete_allows_active() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["first", "second"]);
    install_model(root.path(), "first");
    let store = wispr_core::store::ModelStore::new(root.path());
    assert!(matches!(
        store.activate(&manifest, &model_id("second")),
        Err(CoreError::ModelNotInstalled(_))
    ));
    store
        .activate(&manifest, &model_id("first"))
        .expect("activate");
    assert_eq!(
        store.active(&manifest).map(|entry| entry.id().clone()),
        Some(model_id("first"))
    );
    store
        .delete(&manifest, &model_id("first"))
        .expect("delete active model");
    assert!(store.installed(&manifest).is_empty());
    assert!(store.active(&manifest).is_none());
    assert!(!root.path().join("active-model.json").exists());
    assert!(matches!(
        store.delete(&manifest, &model_id("unknown")),
        Err(CoreError::UnknownModel(_))
    ));
    store
        .delete(&manifest, &model_id("second"))
        .expect("delete absent model");
}

#[test]
fn delete_active_model_leaves_the_other_installed_without_switching() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["first", "second"]);
    install_model(root.path(), "first");
    install_model(root.path(), "second");
    let store = wispr_core::store::ModelStore::new(root.path());
    store
        .activate(&manifest, &model_id("first"))
        .expect("activate");
    store
        .delete(&manifest, &model_id("first"))
        .expect("delete active model");
    assert_eq!(store.installed(&manifest), vec![model_id("second")]);
    assert!(store.active(&manifest).is_none());
    assert!(!root.path().join("active-model.json").exists());
    assert!(!root.path().join("models/first").exists());
    assert_eq!(store.bytes_used().expect("storage"), 4);
    store
        .activate(&manifest, &model_id("second"))
        .expect("activate remaining model");
    assert_eq!(
        store.active(&manifest).map(|entry| entry.id().clone()),
        Some(model_id("second"))
    );
}

#[test]
fn delete_the_only_model_leaves_no_active_model() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["only"]);
    install_model(root.path(), "only");
    let store = wispr_core::store::ModelStore::new(root.path());
    store
        .activate(&manifest, &model_id("only"))
        .expect("activate");
    store
        .delete(&manifest, &model_id("only"))
        .expect("delete the only model");
    assert!(store.installed(&manifest).is_empty());
    assert!(store.active(&manifest).is_none());
    assert!(!root.path().join("active-model.json").exists());
    assert_eq!(store.bytes_used().expect("storage"), 0);
}

#[test]
fn deleting_a_missing_model_clears_a_stale_active_state() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["only"]);
    fs::create_dir_all(root.path().join("models")).expect("models directory");
    fs::write(
        root.path().join("active-model.json"),
        r#"{"version":1,"id":"only"}"#,
    )
    .expect("active state");
    let store = wispr_core::store::ModelStore::new(root.path());
    assert!(store.active(&manifest).is_none());
    store
        .delete(&manifest, &model_id("only"))
        .expect("delete missing active model");
    assert!(!root.path().join("active-model.json").exists());
    install_model(root.path(), "only");
    assert!(
        store.active(&manifest).is_none(),
        "a deleted choice must not become active again"
    );
}

#[cfg(unix)]
#[test]
fn delete_clears_active_before_a_failed_model_removal() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["only"]);
    install_model(root.path(), "only");
    let store = wispr_core::store::ModelStore::new(root.path());
    store
        .activate(&manifest, &model_id("only"))
        .expect("activate");
    let models = root.path().join("models");
    fs::set_permissions(&models, fs::Permissions::from_mode(0o555)).expect("read-only models");
    let probe = models.join("probe");
    if fs::write(&probe, b"x").is_ok() {
        // Privileges ignore directory permissions here, so the failure cannot be staged.
        fs::set_permissions(&models, fs::Permissions::from_mode(0o755)).expect("restore models");
        return;
    }
    let error = store
        .delete(&manifest, &model_id("only"))
        .expect_err("read-only models dir blocks the rename");
    assert!(matches!(error, CoreError::Io(_)), "unexpected error");
    fs::set_permissions(&models, fs::Permissions::from_mode(0o755)).expect("restore models");
    assert!(store.active(&manifest).is_none());
    assert!(!root.path().join("active-model.json").exists());
    assert_eq!(store.installed(&manifest), vec![model_id("only")]);
    assert_eq!(store.bytes_used().expect("storage"), 4);
}

#[test]
fn invalid_or_untrusted_active_state_is_treated_as_missing() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["first"]);
    let store = wispr_core::store::ModelStore::new(root.path());
    let state = root.path().join("active-model.json");
    install_model(root.path(), "first");
    fs::write(&state, r#"{"version":1,"id":"first"}"#).expect("state");
    assert!(store.active(&manifest).is_some(), "control: valid state");
    for contents in [
        "garbage",
        r#"{"version":1,"id":"../../x"}"#,
        r#"{"version":2,"id":"first"}"#,
    ] {
        fs::write(&state, contents).expect("state");
        assert!(store.active(&manifest).is_none());
    }
    fs::write(&state, vec![b'x'; 4097]).expect("oversized state");
    assert!(store.active(&manifest).is_none());
}

#[test]
fn delete_removes_only_the_requested_model() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest(&["first", "second"]);
    install_model(root.path(), "first");
    install_model(root.path(), "second");
    let store = wispr_core::store::ModelStore::new(root.path());
    store
        .activate(&manifest, &model_id("first"))
        .expect("activate");
    store
        .delete(&manifest, &model_id("second"))
        .expect("delete inactive model");
    assert_eq!(store.installed(&manifest), vec![model_id("first")]);
    assert_eq!(
        store.active(&manifest).map(|entry| entry.id().clone()),
        Some(model_id("first"))
    );
    assert_eq!(store.bytes_used().expect("storage"), 4);
}

#[cfg(unix)]
#[test]
fn symlinked_model_directory_is_not_installed_or_followed() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().expect("root");
    let outside = tempfile::tempdir().expect("outside");
    fs::write(outside.path().join("model.bin"), b"data").expect("outside model");
    fs::create_dir_all(root.path().join("models")).expect("models dir");
    symlink(outside.path(), root.path().join("models/first")).expect("symlink");
    let manifest = manifest(&["first"]);
    let store = wispr_core::store::ModelStore::new(root.path());
    assert!(store.installed(&manifest).is_empty());
    assert_eq!(store.bytes_used().expect("storage"), 0);
}

#[test]
fn active_file_atomically_switches_between_models_for_concurrent_readers() -> Result<()> {
    let root = tempfile::tempdir()?;
    let manifest = manifest(&["first", "second"]);
    install_model(root.path(), "first");
    install_model(root.path(), "second");
    let store = Arc::new(wispr_core::store::ModelStore::new(root.path()));
    store.activate(&manifest, &model_id("first"))?;
    let barrier = Arc::new(Barrier::new(2));
    let writer_done = Arc::new(AtomicBool::new(false));
    let reader_store = Arc::clone(&store);
    let reader_manifest = manifest.clone();
    let reader_barrier = Arc::clone(&barrier);
    let reader_done = Arc::clone(&writer_done);
    let reader = thread::spawn(move || {
        reader_barrier.wait();
        let mut reads = 0;
        while !reader_done.load(Ordering::Acquire) {
            assert!(matches!(
                reader_store
                    .active(&reader_manifest)
                    .as_ref()
                    .map(|entry| entry.id().as_str()),
                Some("first" | "second")
            ));
            reads += 1;
        }
        assert!(reads > 0);
    });
    barrier.wait();
    for index in 0..200 {
        store.activate(
            &manifest,
            &model_id(if index % 2 == 0 { "second" } else { "first" }),
        )?;
    }
    writer_done.store(true, Ordering::Release);
    reader.join().expect("reader");
    Ok(())
}

#[test]
fn a_model_removed_from_the_list_stays_installed_and_usable() {
    let root = tempfile::tempdir().expect("root");
    let old_list = manifest(&["kept", "removed"]);
    let removed = old_list.models()[1].clone();
    install_model(root.path(), "removed");
    fs::write(
        root.path()
            .join("models/removed")
            .join(wispr_core::store::ENTRY_FILE),
        removed.to_json().expect("entry json"),
    )
    .expect("saved entry");
    let new_list = manifest(&["kept"]);
    let store = wispr_core::store::ModelStore::new(root.path());
    assert_eq!(store.installed(&new_list), vec![model_id("removed")]);
    assert_eq!(
        store.entry(&new_list, &model_id("removed")),
        Some(removed.clone())
    );
    store
        .activate(&new_list, &model_id("removed"))
        .expect("activate removed model");
    assert_eq!(store.active(&new_list), Some(removed));
    store
        .delete(&new_list, &model_id("removed"))
        .expect("delete removed model");
    assert!(store.installed(&new_list).is_empty());
    assert!(store.active(&new_list).is_none());
}

#[test]
fn a_saved_entry_for_another_id_or_a_corrupt_one_is_not_trusted() {
    let root = tempfile::tempdir().expect("root");
    let list = manifest(&["first"]);
    install_model(root.path(), "first");
    install_model(root.path(), "other");
    let saved = |id: &str, bytes: &[u8]| {
        fs::write(
            root.path()
                .join("models")
                .join(id)
                .join(wispr_core::store::ENTRY_FILE),
            bytes,
        )
        .expect("saved entry")
    };
    saved(
        "other",
        list.models()[0].to_json().expect("json").as_bytes(),
    );
    saved("first", b"{");
    let store = wispr_core::store::ModelStore::new(root.path());
    assert_eq!(
        store.installed(&list),
        vec![model_id("first")],
        "falls back to the list for a corrupt saved entry"
    );
}

#[test]
fn stt_and_tts_active_models_are_independent_and_reject_cross_kind() {
    use wispr_core::manifest::ModelKind;

    let root = tempfile::tempdir().expect("root");
    let mixed = ModelManifest::parse(
        &serde_json::json!({
            "version": 1,
            "models": [
                {
                    "id": "stt-one", "tier": "lite", "languages": ["en"],
                    "license": "MIT", "attribution": "test", "recommend_min_ram_bytes": 0,
                    "engine": {"type": "moonshine-v2", "encoder": "model.bin", "merged_decoder": "model.bin", "tokens": "model.bin"},
                    "files": [{"name": "model.bin", "url": "https://huggingface.co/example/stt/resolve/0123456789abcdef0123456789abcdef01234567/model.bin", "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes": 4}]
                },
                {
                    "id": "tts-one", "tier": "standard", "languages": ["en"],
                    "license": "MIT", "attribution": "test", "recommend_min_ram_bytes": 0,
                    "engine": {"type": "kokoro", "model": "model.bin", "voices": "model.bin", "tokens": "model.bin", "lexicon": "model.bin"},
                    "files": [{"name": "model.bin", "url": "https://huggingface.co/example/tts/resolve/0123456789abcdef0123456789abcdef01234567/model.bin", "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes": 4}]
                }
            ]
        })
        .to_string(),
    )
    .expect("mixed manifest");

    install_model(root.path(), "stt-one");
    install_model(root.path(), "tts-one");
    let store = wispr_core::store::ModelStore::new(root.path());

    assert_eq!(
        store.installed_for(&mixed, ModelKind::Stt),
        vec![model_id("stt-one")]
    );
    assert_eq!(
        store.installed_for(&mixed, ModelKind::Tts),
        vec![model_id("tts-one")]
    );

    // Cross-kind activation is refused.
    assert!(matches!(
        store.activate_for(&mixed, ModelKind::Stt, &model_id("tts-one")),
        Err(CoreError::WrongModelKind)
    ));
    assert!(matches!(
        store.activate_for(&mixed, ModelKind::Tts, &model_id("stt-one")),
        Err(CoreError::WrongModelKind)
    ));

    // Both kinds can be active simultaneously without overwriting each other.
    store
        .activate_for(&mixed, ModelKind::Stt, &model_id("stt-one"))
        .expect("activate stt");
    store
        .activate_for(&mixed, ModelKind::Tts, &model_id("tts-one"))
        .expect("activate tts");
    assert_eq!(
        store
            .active_for(&mixed, ModelKind::Stt)
            .map(|e| e.id().clone()),
        Some(model_id("stt-one"))
    );
    assert_eq!(
        store
            .active_for(&mixed, ModelKind::Tts)
            .map(|e| e.id().clone()),
        Some(model_id("tts-one"))
    );
    assert!(root.path().join("active-model.json").exists());
    assert!(root.path().join("active-tts-model.json").exists());

    // Deleting the TTS model clears active-tts-model.json and leaves STT active.
    store
        .delete(&mixed, &model_id("tts-one"))
        .expect("delete tts");
    assert!(store.active_for(&mixed, ModelKind::Tts).is_none());
    assert!(!root.path().join("active-tts-model.json").exists());
    assert_eq!(
        store
            .active_for(&mixed, ModelKind::Stt)
            .map(|e| e.id().clone()),
        Some(model_id("stt-one"))
    );
}
