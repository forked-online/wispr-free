#![cfg(feature = "model-tests")]

use std::fs;
use std::path::{Path, PathBuf};
use wispr_android::Engine;
use wispr_core::bench::{read_wav, wer::normalize};
use wispr_core::manifest::ModelManifest;
use wispr_core::store::ModelStore;

fn models_root() -> PathBuf {
    std::env::var_os("WISPR_MODELS_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME is set")).join(".cache/wispr-free")
        })
}

fn copy_model_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(std::io::Error::other("model source is not a regular file"));
    }
    if fs::hard_link(source, destination).is_err() {
        fs::copy(source, destination)?;
    }
    Ok(())
}

#[test]
fn engine_loads_activated_copied_moonshine_and_transcribes_fixture() {
    let manifest = ModelManifest::bundled().expect("bundled manifest");
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id().as_str() == "moonshine-tiny-en-v2")
        .expect("Moonshine manifest entry");
    let temporary = tempfile::tempdir().expect("temporary model root");
    let store = ModelStore::new(temporary.path());
    let model_dir = store.model_dir(entry.id());
    fs::create_dir_all(&model_dir).expect("temporary model directory");
    let source_dir = models_root().join("models").join(entry.id().as_str());
    for file in entry.files() {
        copy_model_file(
            &source_dir.join(file.name().as_str()),
            &model_dir.join(file.name().as_str()),
        )
        .expect("copy installed model file");
    }
    store
        .activate(&manifest, entry.id())
        .expect("activate temporary copy");
    let engine =
        Engine::load(temporary.path().to_string_lossy().into_owned()).expect("load Engine");
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wispr-core/tests/fixtures/worn-out.wav");
    let pcm = read_wav(fixture)
        .expect("fixture is 16 kHz mono PCM16")
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect();
    let transcript = engine.transcribe_pcm16(pcm).expect("transcribe fixture");
    assert_eq!(
        normalize(&transcript),
        normalize("I have thought about it until I am worn out")
    );
}
