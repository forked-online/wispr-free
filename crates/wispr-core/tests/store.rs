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
fn activation_requires_installed_manifest_model_and_delete_refuses_active() {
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
        store.active(&manifest).map(|entry| entry.id()),
        Some(&model_id("first"))
    );
    assert!(matches!(
        store.delete(&manifest, &model_id("first")),
        Err(CoreError::ModelInUse(_))
    ));
    assert!(matches!(
        store.delete(&manifest, &model_id("unknown")),
        Err(CoreError::UnknownModel(_))
    ));
    store
        .delete(&manifest, &model_id("second"))
        .expect("delete absent model");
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
