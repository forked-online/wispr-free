//! What is read aloud must never reach the native library's log, which is logcat on a phone.
//! Supertonic gets text, so its text is filtered and a broken model must fail while loading.
//!
//! Run with `WISPR_SUPERTONIC_DIR=<folder with the seven model files> cargo test ... -- --ignored`.
#![cfg(feature = "sherpa")]

use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use wispr_core::manifest::ModelManifest;
use wispr_core::sherpa_tts::{SherpaTts, TtsSynthesizer};
use wispr_core::store::ModelStore;

const ID: &str = "supertonic-tts-int8";
const SECRET: &str = "XyzzySecretToken";
const CHILD: &str = "WISPR_SUPERTONIC_CHILD";

/// The library writes to the process's own stderr and can end the process, so each case runs in a
/// child process.
fn run_child(test: &str, case: &str) -> (Output, String) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", test, "--nocapture"])
        .env(CHILD, case)
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    println!("child {case:?}, {}:\n{log}", output.status);
    (output, log)
}

fn assert_no_text(log: &str) {
    let log = log.to_lowercase();
    for part in ["xyzzy", "secret", "🎉", "தமிழ்"] {
        assert!(!log.contains(part), "{part:?} was logged");
    }
}

/// Installs a copy of the real model after `change` and loads it. The list entry gets the sizes of
/// the changed files, as for a Hugging Face import.
fn load(change: impl FnOnce(&Path)) -> wispr_core::Result<SherpaTts> {
    let source = PathBuf::from(std::env::var_os("WISPR_SUPERTONIC_DIR").unwrap());
    let root = tempfile::tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let mut list: serde_json::Value =
        serde_json::from_str(include_str!("../assets/models.json")).unwrap();
    let model = list["models"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|model| model["id"] == ID)
        .unwrap();
    let files = model["files"].as_array_mut().unwrap();
    let dir = root.path().join("changed");
    std::fs::create_dir_all(&dir).unwrap();
    for file in files.iter() {
        let name = file["name"].as_str().unwrap();
        std::fs::copy(source.join(name), dir.join(name)).unwrap();
    }
    change(&dir);
    for file in files.iter_mut() {
        let size = std::fs::metadata(dir.join(file["name"].as_str().unwrap()))
            .unwrap()
            .len();
        file["size_bytes"] = size.into();
    }
    let manifest = ModelManifest::parse(&list.to_string()).unwrap();
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id().as_str() == ID)
        .unwrap();
    let installed = store.model_dir(entry.id());
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::rename(&dir, &installed).unwrap();
    SherpaTts::load(&store, entry, NonZeroU8::new(4).unwrap())
}

#[test]
#[ignore = "needs the Supertonic model"]
fn supertonic_never_logs_what_it_reads() {
    if std::env::var_os(CHILD).is_some() {
        return speak();
    }
    let (output, log) = run_child("supertonic_never_logs_what_it_reads", "speak");
    assert!(output.status.success());
    assert!(
        log.contains("spoke every sentence"),
        "the child did its work"
    );
    assert_no_text(&log);
    assert!(!log.contains("Text:"));
}

fn speak() {
    let tts = load(|_| {}).unwrap();
    let samples = |text: &str, speed: f32| tts.synthesize(text, speed, 0).unwrap().len();

    for text in ["🎉🎉", "தமிழ்", "🎉🎉 தமிழ்"] {
        assert_eq!(samples(text, 1.0), 0, "nothing here can be read");
    }
    let mixed = format!("The tests 🎉🎉 {SECRET} pass தமிழ் on “Linux” in the café now.");
    assert!(
        samples(&mixed, 1.0) > 24_000,
        "the known words are still read"
    );
    // Other ways into the library: very short, very long, extreme speeds, an unknown speaker.
    let long = format!("{SECRET} ").repeat(20);
    for speed in [0.5, 1.0, 2.5] {
        for text in [".", "a", "-", "'", mixed.as_str(), long.as_str()] {
            assert!(samples(text, speed) > 0);
        }
    }
    assert!(!tts.synthesize(&mixed, 1.0, i32::MAX).unwrap().is_empty());
    println!("spoke every sentence");
}

#[test]
#[ignore = "needs the Supertonic model"]
fn a_broken_supertonic_model_fails_while_loading() {
    if let Some(case) = std::env::var_os(CHILD) {
        return load_broken(case.to_str().unwrap());
    }
    // The library itself ends the process when two of its parts don't fit together. That is still
    // before any text is read.
    for (case, refused) in [
        ("vocoder garbage", true),
        ("indexer cut", true),
        ("indexer empty of characters", true),
        ("voice garbage", true),
        ("voice cut", true),
        ("wrong duration output", true),
        ("voice wrong shape", false),
        ("vocoder is another model", false),
    ] {
        let (output, log) = run_child("a_broken_supertonic_model_fails_while_loading", case);
        assert!(!log.contains("loaded"), "{case}: text could be read");
        if refused {
            assert!(output.status.success(), "{case}: ended the process");
            assert!(log.contains("load refused"), "{case}");
        }
        assert_no_text(&log);
    }
}

/// A duration predictor that returns its third input, so one number per character instead of one.
/// The library then logs the sentence. Written by hand in ONNX's protobuf format.
fn copies_its_mask() -> Vec<u8> {
    fn field(number: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![number << 3 | 2, u8::try_from(value.len()).unwrap()];
        out.extend(value);
        out
    }
    fn number(field: u8, value: u8) -> Vec<u8> {
        vec![field << 3, value]
    }
    fn tensor(name: &[u8], element_type: u8) -> Vec<u8> {
        let kind = field(1, &number(1, element_type));
        [field(1, name), field(2, &kind)].concat()
    }
    const FLOAT: u8 = 1;
    const INT64: u8 = 7;
    let copy = [field(1, b"mask"), field(2, b"out"), field(4, b"Identity")].concat();
    let graph = [
        field(1, &copy),
        field(2, b"g"),
        field(11, &tensor(b"ids", INT64)),
        field(11, &tensor(b"style", FLOAT)),
        field(11, &tensor(b"mask", FLOAT)),
        field(12, &tensor(b"out", FLOAT)),
    ]
    .concat();
    [number(1, 8), field(7, &graph), field(8, &number(2, 13))].concat()
}

fn load_broken(case: &str) {
    let result = load(|dir| {
        let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
        let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
        match case {
            "vocoder garbage" => write("vocoder.int8.onnx", &[0x5a; 4096]),
            "indexer cut" => write("unicode_indexer.bin", &read("unicode_indexer.bin")[..4097]),
            "indexer empty of characters" => write("unicode_indexer.bin", &[0xff; 262_144]),
            "voice garbage" => write("voice.bin", &[0x5a; 4096]),
            "voice cut" => write("voice.bin", &read("voice.bin")[..4096]),
            "voice wrong shape" => {
                // Swaps two sizes of the first tensor, so the file is valid but fits no model.
                let mut voice = read("voice.bin");
                let (left, right) = voice[8..24].split_at_mut(8);
                left.swap_with_slice(right);
                write("voice.bin", &voice);
            }
            "wrong duration output" => write("duration_predictor.int8.onnx", &copies_its_mask()),
            "vocoder is another model" => {
                write("vocoder.int8.onnx", &read("duration_predictor.int8.onnx"));
            }
            _ => panic!("unknown case {case}"),
        }
    });
    match result {
        Err(error) => println!("load refused: {error}"),
        Ok(tts) => {
            println!("loaded");
            let _ = tts.synthesize(SECRET, 1.0, 0);
        }
    }
}
