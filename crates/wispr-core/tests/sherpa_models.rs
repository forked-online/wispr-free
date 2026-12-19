#![cfg(feature = "model-tests")]

use sherpa_onnx::Wave;
use std::path::PathBuf;
use std::time::Instant;
use wispr_core::audio::AudioBuffer;
use wispr_core::manifest::ModelManifest;
use wispr_core::sherpa::SherpaTranscriber;
use wispr_core::store::ModelStore;
use wispr_core::transcribe::{Session, Transcriber};

const MODEL_IDS: [&str; 3] = [
    "parakeet-tdt-0-6b-v2-int8",
    "parakeet-tdt-110m-int8",
    "moonshine-tiny-en-v2",
];
const EXPECTED: &str = "I have thought about it until I am worn out";

fn models_root() -> PathBuf {
    std::env::var_os("WISPR_MODELS_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME is set")).join(".cache/wispr-free")
        })
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|character| character.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        })
        .filter(|word: &String| !word.is_empty())
        .collect()
}

#[test]
fn all_english_models_transcribe_the_fixture() {
    let manifest = ModelManifest::bundled().expect("bundled model manifest is valid");
    let store = ModelStore::new(models_root());
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/worn-out.wav");
    let fixture_path = fixture.to_str().expect("fixture path is UTF-8");
    let wave = Wave::read(fixture_path).expect("read committed fixture WAV");
    assert_eq!(wave.sample_rate(), 16_000, "fixture must be 16 kHz");
    let samples: Vec<i16> = wave
        .samples()
        .iter()
        .map(|sample| {
            assert!(sample.is_finite() && (-1.0..=1.0).contains(sample));
            (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16
        })
        .collect();
    let expected = words(EXPECTED);

    for id in MODEL_IDS {
        let entry = manifest
            .models()
            .iter()
            .find(|entry| entry.id().as_str() == id)
            .unwrap_or_else(|| panic!("manifest is missing model {id}"));
        assert!(
            store.is_installed(entry),
            "model {id} is missing or incomplete at {}",
            store.model_dir(entry.id()).display()
        );
        let transcriber =
            SherpaTranscriber::load(&store, entry, std::num::NonZeroU8::new(4).unwrap())
                .unwrap_or_else(|error| panic!("could not load model {id}: {error}"));
        assert_eq!(transcriber.transcribe(&[]).unwrap(), "");
        let started = Instant::now();
        let actual = Session::new(transcriber)
            .finish(audio_from_samples(&samples))
            .unwrap_or_else(|error| panic!("model {id} failed to transcribe fixture: {error}"));
        let elapsed = started.elapsed();
        println!("model={id} elapsed_ms={}", elapsed.as_millis());
        assert_eq!(
            words(&actual),
            expected,
            "transcript mismatch for model {id}: {actual}"
        );
    }
}

fn audio_from_samples(samples: &[i16]) -> AudioBuffer {
    let mut audio = AudioBuffer::new();
    audio.push(samples);
    audio
}
