use std::path::{Path, PathBuf};
use wispr_android::{BindError, Engine};
use wispr_core::bench::{load_clips, read_wav, wer::normalize};
use wispr_core::manifest::{ModelEntry, ModelManifest};
use wispr_core::store::ModelStore;

const ID: &str = "tinyasr-en-es-it-pt";

/// An empty store, the entry of the English pack and the folder its files go in.
fn store() -> (tempfile::TempDir, ModelEntry, PathBuf) {
    let entry = ModelManifest::bundled()
        .expect("bundled manifest")
        .models()
        .iter()
        .find(|entry| entry.id().as_str() == ID)
        .expect("TinyASR entry")
        .clone();
    let root = tempfile::tempdir().expect("root");
    let dir = ModelStore::new(root.path()).model_dir(entry.id());
    std::fs::create_dir_all(&dir).expect("model directory");
    (root, entry, dir)
}

fn load(root: &Path) -> Result<std::sync::Arc<Engine>, BindError> {
    Engine::load_model(root.to_string_lossy().into_owned(), ID.into())
}

#[test]
fn a_tinyasr_model_goes_to_the_tinyasr_engine() {
    let (root, entry, dir) = store();
    for file in entry.files() {
        // Sparse zeros of the right size: installed, but no gzip file.
        std::fs::File::create(dir.join(file.name().as_str()))
            .and_then(|created| created.set_len(file.size_bytes()))
            .expect("file");
    }
    match load(root.path()) {
        Err(BindError::Failed { detail }) => {
            assert!(detail.contains("silero_vad.onnx.gz is damaged"), "{detail}");
        }
        Err(error) => panic!("{error}"),
        Ok(_) => panic!("loaded zeros"),
    }
}

/// cargo test --release -p wispr-android --test tinyasr_engine -- --ignored
#[test]
#[ignore = "needs the downloaded TinyASR packs"]
fn engine_loads_the_real_pack_and_transcribes() {
    let source = std::env::var_os("WISPR_TINYASR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME is set"))
                .join(".cache/wispr-free/tinyasr-spike")
        });
    let (root, entry, dir) = store();
    for file in entry.files() {
        let name = file.name().as_str();
        std::fs::copy(source.join(name), dir.join(name)).expect("copy cached file");
    }
    let engine = load(root.path()).expect("load Engine");
    assert_eq!(engine.model_id(), ID);
    let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/clips");
    let expected = load_clips(&clips)
        .expect("clips")
        .into_iter()
        .find(|clip| clip.file.as_str() == "short-01.wav")
        .expect("short-01")
        .text;
    let pcm = read_wav(clips.join("short-01.wav"))
        .expect("clip")
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect();
    let transcript = engine.transcribe_pcm16(pcm).expect("transcribe");
    assert_eq!(normalize(&transcript), normalize(&expected));
}
