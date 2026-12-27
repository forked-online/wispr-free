//! Numbers from comparing voices on this phone (#138). Never the text or the audio: only times,
//! lengths and memory. Kept apart from `compare.rs`, whose numbers mean something else.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::compare::{load_results, rank, save_results};
use crate::manifest::{ModelEntry, ModelKind, ModelManifest, Status};
use crate::Result;

pub const RESULTS_FILE: &str = "tts-compare-results.json";

/// One voice's last measurement on this phone.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TtsMeasurement {
    pub id: String,
    pub load_ms: u64,
    /// From the start of synthesis to the first audio.
    pub ttfa_ms: u64,
    /// For the whole sample text.
    pub synth_ms: u64,
    /// Length of the speech it made.
    pub audio_ms: u64,
    /// `VmHWM` of the helper process; `None` when the phone didn't report it.
    pub peak_bytes: Option<u64>,
    /// Seconds since 1970.
    pub date: u64,
}

/// A missing, oversized, broken or unknown-version file counts as no measurements.
pub fn load(root: &Path) -> Vec<TtsMeasurement> {
    load_results(root, RESULTS_FILE, |m: &TtsMeasurement| &m.id)
}

/// Keeps one measurement per voice: a new one replaces the old, a failed voice loses its old one.
pub fn record(root: &Path, measured: &[TtsMeasurement], failed: &[&str]) -> Result<()> {
    let mut results = load(root);
    results.retain(|old| {
        !failed.contains(&old.id.as_str()) && !measured.iter().any(|new| new.id == old.id)
    });
    results.extend_from_slice(measured);
    save_results(root, RESULTS_FILE, results, |m| m.date)
}

/// The voice to suggest. A measured, stable voice that spoke at least as fast as it is heard on
/// this phone beats the RAM rule; among those, the one the list ranks highest.
pub fn recommend<'a>(
    manifest: &'a ModelManifest,
    total_ram_bytes: u64,
    measured: &[TtsMeasurement],
) -> Option<&'a ModelEntry> {
    manifest
        .models()
        .iter()
        .filter(|entry| entry.kind() == ModelKind::Tts && entry.status() == Status::Stable)
        .filter(|entry| {
            measured
                .iter()
                .any(|m| m.id == entry.id().as_str() && m.audio_ms > 0 && m.synth_ms <= m.audio_ms)
        })
        .max_by_key(|entry| rank(entry))
        .or_else(|| manifest.recommend_for(ModelKind::Tts, total_ram_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measurement(id: &str, synth_ms: u64, audio_ms: u64) -> TtsMeasurement {
        TtsMeasurement {
            id: id.into(),
            load_ms: 800,
            ttfa_ms: 230,
            synth_ms,
            audio_ms,
            peak_bytes: Some(300_000_000),
            date: 1_766_000_000,
        }
    }

    #[test]
    fn a_run_replaces_measured_voices_drops_failed_ones_and_keeps_the_rest() {
        let root = tempfile::tempdir().unwrap();
        assert!(load(root.path()).is_empty(), "nothing saved yet");
        record(
            root.path(),
            &[
                measurement("a", 900, 15_000),
                measurement("b", 500, 15_000),
                measurement("skipped", 700, 15_000),
            ],
            &[],
        )
        .unwrap();
        record(root.path(), &[measurement("a", 700, 14_000)], &["b"]).unwrap();
        assert_eq!(
            load(root.path()),
            [
                measurement("skipped", 700, 15_000),
                measurement("a", 700, 14_000)
            ]
        );
    }

    #[test]
    fn the_file_holds_numbers_only_and_the_speech_to_text_results_stay_as_they_are() {
        let root = tempfile::tempdir().unwrap();
        let speech = root.path().join(crate::compare::RESULTS_FILE);
        std::fs::write(&speech, "untouched").unwrap();
        record(root.path(), &[measurement("a", 900, 15_000)], &[]).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.path().join(RESULTS_FILE)).unwrap())
                .unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"version": 1, "results": [{
                "id": "a", "load_ms": 800, "ttfa_ms": 230, "synth_ms": 900, "audio_ms": 15_000,
                "peak_bytes": 300_000_000, "date": 1_766_000_000
            }]})
        );
        assert_eq!(std::fs::read_to_string(speech).unwrap(), "untouched");
    }

    #[test]
    fn a_broken_oversized_or_unknown_version_file_counts_as_none() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(RESULTS_FILE);
        let file = |version: u32, id: &str, pad: usize| {
            serde_json::json!({"version": version, "results": [measurement(id, 1, 1)], "pad": "x".repeat(pad)})
                .to_string()
        };
        std::fs::write(&path, file(1, "a", 0)).unwrap();
        assert_eq!(load(root.path()).len(), 1);
        for bad in [
            "{".to_owned(),
            file(2, "a", 0),
            file(1, "a", 70_000),
            file(1, "../x", 0),
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(load(root.path()).is_empty());
        }
        record(root.path(), &[measurement("a", 1, 1)], &[]).unwrap();
        assert_eq!(load(root.path()).len(), 1, "a broken file is replaced");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_not_followed_and_a_new_run_replaces_only_the_link() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        record(elsewhere.path(), &[measurement("a", 1, 1)], &[]).unwrap();
        let target = elsewhere.path().join(RESULTS_FILE);
        std::os::unix::fs::symlink(&target, root.path().join(RESULTS_FILE)).unwrap();
        assert!(load(root.path()).is_empty());
        record(root.path(), &[measurement("b", 1, 1)], &[]).unwrap();
        assert_eq!(load(root.path()), [measurement("b", 1, 1)]);
        assert_eq!(load(elsewhere.path()), [measurement("a", 1, 1)]);
    }

    #[test]
    fn a_full_file_drops_its_oldest_results_and_stays_readable() {
        let root = tempfile::tempdir().unwrap();
        let many: Vec<_> = (0..700u64)
            .map(|n| TtsMeasurement {
                // The newest come first, so that the date decides and not the position.
                date: 10_000 - n,
                ..measurement(&format!("{n:0>64}"), 1, 1)
            })
            .collect();
        record(root.path(), &many, &[]).unwrap();
        let saved = load(root.path());
        assert!(saved.len() > 100, "kept {}", saved.len());
        assert_eq!(saved, many[..saved.len()], "the newest ones");

        let latest = TtsMeasurement {
            date: 20_000,
            ..measurement("latest", 1, 1)
        };
        record(root.path(), std::slice::from_ref(&latest), &[]).unwrap();
        let saved = load(root.path());
        assert_eq!(saved.last(), Some(&latest));
        assert_eq!(saved.first(), many.first());
    }

    fn manifest() -> ModelManifest {
        let model = |id: &str, tier: &str, threshold: Option<u64>, status: &str, voice: bool| {
            let engine = if voice {
                serde_json::json!({"type":"kokoro", "model":"m.bin", "voices":"m.bin", "tokens":"m.bin", "lexicon":"m.bin"})
            } else {
                serde_json::json!({"type":"moonshine-v2", "encoder":"m.bin", "merged_decoder":"m.bin", "tokens":"m.bin"})
            };
            serde_json::json!({
                "id": id, "tier": tier, "status": status, "languages": ["en"], "license": "MIT",
                "attribution": "test", "recommend_min_ram_bytes": threshold, "engine": engine,
                "files": [{"name":"m.bin", "url":"https://huggingface.co/t/m/resolve/0123456789abcdef0123456789abcdef01234567/m.bin",
                    "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":1}]
            })
        };
        ModelManifest::parse(
            &serde_json::json!({"version": 1, "models": [
                model("speech", "high", Some(0), "stable", false),
                model("lite", "lite", Some(0), "stable", true),
                model("standard", "standard", Some(6_000_000_000), "stable", true),
                model("high", "high", Some(12_000_000_000), "stable", true),
                model("unguessed", "high", None, "stable", true),
                model("trial", "high", Some(0), "testing", true),
            ]})
            .to_string(),
        )
        .unwrap()
    }

    fn pick(ram: u64, measured: &[TtsMeasurement]) -> Option<String> {
        recommend(&manifest(), ram, measured).map(|entry| entry.id().to_string())
    }

    #[test]
    fn without_measurements_the_ram_rule_guesses_a_voice() {
        assert_eq!(pick(8_000_000_000, &[]).as_deref(), Some("standard"));
    }

    #[test]
    fn a_voice_as_fast_as_speech_beats_the_ram_rule() {
        let lite = measurement("lite", 300, 3000);
        assert_eq!(
            pick(8_000_000_000, std::slice::from_ref(&lite)).as_deref(),
            Some("lite")
        );
        // Exactly as fast counts; then the tier decides, then the RAM threshold.
        let high = measurement("high", 3000, 3000);
        let unguessed = measurement("unguessed", 300, 3000);
        assert_eq!(
            pick(0, &[lite.clone(), unguessed.clone()]).as_deref(),
            Some("unguessed")
        );
        assert_eq!(pick(0, &[high, unguessed, lite]).as_deref(), Some("high"));
    }

    #[test]
    fn slow_silent_testing_unknown_and_speech_to_text_models_are_not_picked() {
        let measured = [
            measurement("high", 3001, 3000),
            measurement("lite", 0, 0),
            measurement("trial", 100, 3000),
            measurement("gone", 100, 3000),
            measurement("speech", 100, 3000),
        ];
        assert_eq!(pick(8_000_000_000, &measured).as_deref(), Some("standard"));
    }
}
