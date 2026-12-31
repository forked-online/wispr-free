//! The four bundled TinyASR packs, for real. Needs the files of `TelegramMessenger/TinyASR` in
//! `$WISPR_TINYASR_DIR` or ~/.cache/wispr-free/tinyasr-spike, so it runs only when asked:
//! cargo test --release -p wispr-core --features tinyasr,bench --test tinyasr_models -- --ignored
#![cfg(all(feature = "tinyasr", feature = "bench"))]

use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use wispr_core::audio::AudioBuffer;
use wispr_core::bench::{read_wav, wer::normalize};
use wispr_core::manifest::{Engine, ModelEntry, ModelManifest};
use wispr_core::store::ModelStore;
use wispr_core::tinyasr_stt::TinyAsrTranscriber;
use wispr_core::transcribe::{Session, Transcriber};
use wispr_core::CoreError;

fn source() -> PathBuf {
    std::env::var_os("WISPR_TINYASR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME is set"))
                .join(".cache/wispr-free/tinyasr-spike")
        })
}

fn packs() -> Vec<ModelEntry> {
    ModelManifest::bundled()
        .expect("bundled manifest")
        .models()
        .iter()
        .filter(|entry| matches!(entry.engine(), Engine::TinyAsr { .. }))
        .cloned()
        .collect()
}

fn install(store: &ModelStore, entry: &ModelEntry) -> PathBuf {
    let dir = store.model_dir(entry.id());
    std::fs::create_dir_all(&dir).expect("model directory");
    for file in entry.files() {
        let name = file.name().as_str();
        std::fs::copy(source().join(name), dir.join(name)).expect("copy cached file");
    }
    dir
}

fn clip() -> AudioBuffer {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/clips/short-01.wav");
    let mut audio = AudioBuffer::new();
    audio.push(&read_wav(path).expect("clip"));
    audio
}

fn reference() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/clips");
    wispr_core::bench::load_clips(path)
        .expect("clips")
        .into_iter()
        .find(|clip| clip.file.as_str() == "short-01.wav")
        .expect("short-01")
        .text
}

const THREADS: NonZeroU8 = NonZeroU8::MIN.saturating_add(3);

#[test]
#[ignore = "needs the downloaded TinyASR packs"]
fn every_bundled_pack_loads_and_the_english_one_transcribes() {
    let root = tempfile::tempdir().expect("root");
    let store = ModelStore::new(root.path());
    let packs = packs();
    assert_eq!(packs.len(), 4);
    for entry in &packs {
        install(&store, entry);
        let transcriber = TinyAsrTranscriber::load(&store, entry, THREADS)
            .unwrap_or_else(|error| panic!("{}: {error}", entry.id()));
        assert_eq!(transcriber.transcribe(&[]).expect("empty"), "");
        assert_eq!(transcriber.transcribe(&[0.0; 32_000]).expect("silence"), "");
        // The Indian packs get English here, which only shows that they run.
        let text = Session::new(transcriber).finish(clip());
        if entry.id().as_str() == "tinyasr-en-es-it-pt" {
            assert_eq!(
                normalize(&text.expect("transcript")),
                normalize(&reference())
            );
        } else {
            assert!(matches!(text, Ok(_) | Err(CoreError::NoSpeech)));
        }
    }
}

#[test]
#[ignore = "needs the downloaded TinyASR packs"]
fn the_language_detector_knows_every_bundled_language() {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(source().join("tinylid.bin.gz")).expect("tinylid");
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(file), &mut bytes).expect("gzip");
    let lid = tinyasr::lid::Model::from_bytes(&bytes).expect("model");
    for entry in packs() {
        for language in entry.languages() {
            assert!(lid.languages().contains(language), "{language}");
        }
    }
}

#[test]
#[ignore = "needs the downloaded TinyASR packs"]
fn damaged_real_files_are_errors() {
    let root = tempfile::tempdir().expect("root");
    let store = ModelStore::new(root.path());
    let entry = &packs()[0];
    let dir = install(&store, entry);
    for file in entry.files() {
        let path = dir.join(file.name().as_str());
        let good = std::fs::read(&path).expect("file");
        // The same size, so that the store still calls it installed.
        let mut bad = good.clone();
        let middle = bad.len() / 2;
        bad[middle..middle + 64].fill(0xff);
        std::fs::write(&path, &bad).expect("damage");
        assert!(
            matches!(
                TinyAsrTranscriber::load(&store, entry, THREADS),
                Err(CoreError::Transcription(message)) if message.contains(file.name().as_str())
            ),
            "{}",
            file.name().as_str()
        );
        std::fs::write(&path, &good).expect("restore");
    }
}
