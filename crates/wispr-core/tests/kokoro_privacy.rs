//! What is read aloud must never reach the native library's log, which is logcat on a phone.
#![cfg(feature = "sherpa")]

use std::num::NonZeroU8;
use std::path::PathBuf;
use std::process::Command;
use wispr_core::manifest::ModelManifest;
use wispr_core::sherpa_tts::{SherpaTts, TtsSynthesizer};
use wispr_core::store::ModelStore;

const SECRET: &str = "XyzzySecretToken";

/// Run with `WISPR_KOKORO_DIR=<folder with the four model files> cargo test ... -- --ignored`.
#[test]
#[ignore = "needs the Kokoro model"]
fn kokoro_never_logs_a_word_it_does_not_know() {
    if std::env::var_os("WISPR_KOKORO_CHILD").is_some() {
        return speak();
    }
    // The library writes to the process's own stderr, so a child process is needed to read it.
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "kokoro_never_logs_a_word_it_does_not_know",
            "--nocapture",
        ])
        .env("WISPR_KOKORO_CHILD", "1")
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    println!("child output:\n{log}");
    assert!(output.status.success());
    let log = log.to_lowercase();
    assert!(log.contains("spoke 4 sentences"), "the child did its work");
    for word in ["xyzzy", "secret", "oov", "skip", "failed to convert"] {
        assert!(!log.contains(word), "{word:?} was logged");
    }
}

fn speak() {
    let source = PathBuf::from(std::env::var_os("WISPR_KOKORO_DIR").unwrap());
    let root = tempfile::tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let manifest = ModelManifest::bundled().unwrap();
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id().as_str() == "kokoro-int8-en-v1-0")
        .unwrap();
    let dir = store.model_dir(entry.id());
    std::fs::create_dir_all(&dir).unwrap();
    for file in entry.files() {
        let name = file.name().as_str();
        std::fs::copy(source.join(name), dir.join(name)).unwrap();
    }
    let tts = SherpaTts::load(&store, entry, NonZeroU8::new(4).unwrap()).unwrap();
    let samples = |text: &str| tts.synthesize(text, 1.0, 0).unwrap().len();

    let known = samples("The tests pass on Linux now.");
    assert!(known > 24_000, "about two seconds");
    let mixed = samples(&format!(
        "The tests {SECRET} pass on {SECRET}-{SECRET} Linux now."
    ));
    assert!(mixed > 24_000, "the known words are still read");
    // Quotes, brackets and curly apostrophes must not cost a word.
    let quoted = samples("The “tests” (don’t) pass on 'Linux' now.");
    assert!(
        quoted > known,
        "{quoted} samples for more words than {known}"
    );
    assert_eq!(samples(SECRET), 0, "nothing to say, and nothing logged");
    println!("spoke 4 sentences");
}
