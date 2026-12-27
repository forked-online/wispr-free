//! Numbers from "Compare on your phone" (#93). Never the text: only times and memory.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::manifest::{ModelEntry, ModelId, ModelKind, ModelManifest, Status, Tier};
use crate::{CoreError, Result};

pub const RESULTS_FILE: &str = "compare-results.json";

/// One model's last measurement on this phone.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct Measurement {
    pub id: String,
    pub load_ms: u64,
    pub transcribe_ms: u64,
    /// `VmHWM` of the helper process; `None` when the phone didn't report it.
    pub peak_bytes: Option<u64>,
    /// Length of the recording the model transcribed.
    pub audio_ms: u64,
    /// Seconds since 1970.
    pub date: u64,
}

const MAX_RESULTS_BYTES: u64 = 64 * 1024;

#[derive(Deserialize, Serialize)]
struct ResultsFile<T> {
    version: u32,
    results: Vec<T>,
}

/// A missing, oversized, broken or unknown-version file counts as no measurements.
pub fn load(root: &Path) -> Vec<Measurement> {
    load_results(root, RESULTS_FILE, |m: &Measurement| &m.id)
}

/// Shared with `tts_compare`, which keeps other numbers in its own file.
pub(crate) fn load_results<T: DeserializeOwned>(
    root: &Path,
    name: &str,
    id: impl Fn(&T) -> &str,
) -> Vec<T> {
    let path = root.join(name);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return Vec::new();
    };
    if !metadata.is_file() || metadata.len() > MAX_RESULTS_BYTES {
        return Vec::new();
    }
    let mut json = String::new();
    if let Err(error) =
        File::open(&path).and_then(|file| file.take(MAX_RESULTS_BYTES).read_to_string(&mut json))
    {
        eprintln!("Could not read {name}: {error}");
        return Vec::new();
    }
    match serde_json::from_str::<ResultsFile<T>>(&json) {
        Ok(file)
            if file.version == 1
                && file
                    .results
                    .iter()
                    .all(|m| ModelId::try_from(id(m).to_owned()).is_ok()) =>
        {
            file.results
        }
        _ => Vec::new(),
    }
}

/// Leaves out the oldest results when the file would be too large for [`load_results`].
pub(crate) fn save_results<T: Serialize>(
    root: &Path,
    name: &str,
    results: Vec<T>,
    date: impl Fn(&T) -> u64,
) -> Result<()> {
    let mut file = ResultsFile {
        version: 1,
        results,
    };
    let bytes = loop {
        let bytes = serde_json::to_vec(&file)
            .map_err(|error| CoreError::InvalidManifest(error.to_string()))?;
        if u64::try_from(bytes.len()).is_ok_and(|len| len <= MAX_RESULTS_BYTES) {
            break bytes;
        }
        let oldest = file.results.iter().enumerate().min_by_key(|(_, m)| date(m));
        match oldest.map(|(index, _)| index) {
            Some(index) => drop(file.results.remove(index)),
            None => break bytes, // an empty list always fits
        }
    };
    fs::create_dir_all(root)?;
    crate::install::atomic_write(&root.join(name), &bytes)
}

/// Keeps one measurement per model: a new one replaces the old, a failed model loses its old one.
pub fn record(root: &Path, measured: &[Measurement], failed: &[&str]) -> Result<()> {
    let mut results = load(root);
    results.retain(|old| {
        !failed.contains(&old.id.as_str()) && !measured.iter().any(|new| new.id == old.id)
    });
    results.extend_from_slice(measured);
    save_results(root, RESULTS_FILE, results, |m| m.date)
}

/// The speech-to-text model to suggest; see [`recommend_for`].
pub fn recommend<'a>(
    manifest: &'a ModelManifest,
    total_ram_bytes: u64,
    measured: &[Measurement],
) -> Option<&'a ModelEntry> {
    recommend_for(manifest, ModelKind::Stt, total_ram_bytes, measured)
}

/// Looks only at models of `kind`. A measured, stable model that kept up with speech on this phone beats the RAM rule; among
/// those, the one the list ranks highest (largest RAM threshold). Otherwise the RAM rule guesses.
pub fn recommend_for<'a>(
    manifest: &'a ModelManifest,
    kind: ModelKind,
    total_ram_bytes: u64,
    measured: &[Measurement],
) -> Option<&'a ModelEntry> {
    manifest
        .models()
        .iter()
        // A model measured on this phone needs no RAM threshold: Parakeet 0.6B has none (#93).
        .filter(|entry| entry.kind() == kind && entry.status() == Status::Stable)
        .filter(|entry| {
            measured
                .iter()
                .any(|m| m.id == entry.id().as_str() && m.transcribe_ms <= m.audio_ms)
        })
        .max_by_key(|entry| rank(entry))
        .or_else(|| manifest.recommend_for(kind, total_ram_bytes))
}

/// How the list ranks a model: by tier, then by RAM threshold.
pub(crate) fn rank(entry: &ModelEntry) -> (u8, Option<u64>) {
    let tier = match entry.tier() {
        Tier::High => 2,
        Tier::Standard => 1,
        Tier::Lite => 0,
    };
    (tier, entry.recommend_min_ram_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measurement(id: &str, transcribe_ms: u64, audio_ms: u64) -> Measurement {
        Measurement {
            id: id.into(),
            load_ms: 800,
            transcribe_ms,
            peak_bytes: Some(300_000_000),
            audio_ms,
            date: 1_766_000_000,
        }
    }

    #[test]
    fn nothing_saved_reads_as_no_measurements() {
        let root = tempfile::tempdir().unwrap();
        assert!(load(root.path()).is_empty());
    }

    #[test]
    fn a_run_replaces_older_numbers_and_a_failure_drops_them() {
        let root = tempfile::tempdir().unwrap();
        record(
            root.path(),
            &[measurement("a", 900, 3000), measurement("b", 500, 3000)],
            &[],
        )
        .unwrap();
        record(root.path(), &[measurement("a", 700, 4000)], &["b"]).unwrap();
        assert_eq!(load(root.path()), vec![measurement("a", 700, 4000)]);
    }

    #[test]
    fn the_file_holds_numbers_only() {
        let root = tempfile::tempdir().unwrap();
        record(root.path(), &[measurement("a", 900, 3000)], &[]).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.path().join(RESULTS_FILE)).unwrap())
                .unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"version": 1, "results": [{
                "id": "a", "load_ms": 800, "transcribe_ms": 900, "peak_bytes": 300_000_000,
                "audio_ms": 3000, "date": 1_766_000_000
            }]})
        );
    }

    #[test]
    fn a_broken_oversized_or_unknown_version_file_counts_as_none() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(RESULTS_FILE);
        for bad in [
            "{".to_owned(),
            r#"{"version":2,"results":[]}"#.to_owned(),
            format!(
                r#"{{"version":1,"results":[],"pad":"{}"}}"#,
                "x".repeat(70_000)
            ),
            r#"{"version":1,"results":[{"id":"../x","load_ms":1,"transcribe_ms":1,"peak_bytes":null,"audio_ms":1,"date":1}]}"#.to_owned(),
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(load(root.path()).is_empty());
        }
        record(root.path(), &[measurement("a", 1, 1)], &[]).unwrap();
        assert_eq!(load(root.path()).len(), 1, "a broken file is replaced");
    }

    #[test]
    fn a_full_file_drops_its_oldest_results_and_stays_readable() {
        let root = tempfile::tempdir().unwrap();
        let many: Vec<_> = (0..700u64)
            .map(|n| Measurement {
                // The newest come first, so that the date decides and not the position.
                date: 10_000 - n,
                ..measurement(&format!("{n:0>64}"), 1, 1)
            })
            .collect();
        record(root.path(), &many, &[]).unwrap();
        let saved = load(root.path());
        assert!(saved.len() > 100, "kept {}", saved.len());
        assert_eq!(saved, many[..saved.len()], "the newest ones");

        let latest = Measurement {
            date: 20_000,
            ..measurement("latest", 1, 1)
        };
        record(root.path(), std::slice::from_ref(&latest), &[]).unwrap();
        let saved = load(root.path());
        assert_eq!(saved.last(), Some(&latest));
        assert_eq!(saved.first(), many.first());
    }

    fn manifest() -> ModelManifest {
        let model = |id: &str, tier: &str, threshold: Option<u64>, status: &str| {
            serde_json::json!({
                "id": id, "tier": tier, "status": status, "languages": ["en"], "license": "MIT",
                "attribution": "test", "recommend_min_ram_bytes": threshold,
                "engine": {"type":"moonshine-v2", "encoder":"m.bin", "merged_decoder":"m.bin", "tokens":"m.bin"},
                "files": [{"name":"m.bin", "url":"https://huggingface.co/t/m/resolve/0123456789abcdef0123456789abcdef01234567/m.bin",
                    "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":1}]
            })
        };
        ModelManifest::parse(
            &serde_json::json!({"version": 1, "models": [
                model("lite", "lite", Some(0), "stable"),
                model("standard", "standard", Some(6_000_000_000), "stable"),
                model("high", "high", Some(12_000_000_000), "stable"),
                // Like Parakeet 0.6B: never guessed by the RAM rule, but can be measured.
                model("unguessed", "high", None, "stable"),
                model("trial", "lite", Some(0), "testing"),
            ]})
            .to_string(),
        )
        .unwrap()
    }

    fn pick(ram: u64, measured: &[Measurement]) -> Option<String> {
        let manifest = manifest();
        recommend(&manifest, ram, measured).map(|entry| entry.id().to_string())
    }

    #[test]
    fn without_measurements_the_ram_rule_guesses() {
        assert_eq!(pick(8_000_000_000, &[]).as_deref(), Some("standard"));
    }

    #[test]
    fn a_measured_model_that_keeps_up_with_speech_wins_over_the_ram_guess() {
        // The RAM rule says "standard"; on this phone "high" kept up and "standard" didn't run.
        let measured = [
            measurement("high", 2900, 3000),
            measurement("lite", 300, 3000),
        ];
        assert_eq!(pick(8_000_000_000, &measured).as_deref(), Some("high"));
    }

    #[test]
    fn slower_than_speech_testing_and_unknown_models_are_not_picked() {
        let measured = [
            measurement("high", 3100, 3000),
            measurement("trial", 100, 3000),
            measurement("gone", 100, 3000),
        ];
        assert_eq!(pick(8_000_000_000, &measured).as_deref(), Some("standard"));
    }

    #[test]
    fn a_measured_model_without_a_ram_threshold_can_be_recommended() {
        // #93: the RAM rule never picks Parakeet 0.6B; a phone that runs it fast should.
        let measured = [
            measurement("unguessed", 2000, 3000),
            measurement("lite", 300, 3000),
        ];
        assert_eq!(pick(4_000_000_000, &measured).as_deref(), Some("unguessed"));
    }

    #[test]
    fn recommend_for_never_mixes_speech_to_text_and_voices() {
        let file = serde_json::json!({"name":"m.bin",
            "url":"https://huggingface.co/t/m/resolve/0123456789abcdef0123456789abcdef01234567/m.bin",
            "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":1});
        let stt = serde_json::json!({"type":"moonshine-v2", "encoder":"m.bin", "merged_decoder":"m.bin", "tokens":"m.bin"});
        let tts = serde_json::json!({"type":"kokoro", "model":"m.bin", "voices":"m.bin", "tokens":"m.bin", "lexicon":"m.bin"});
        let model = |id: &str, tier: &str, threshold: u64, engine: &serde_json::Value| {
            serde_json::json!({
                "id": id, "tier": tier, "languages": ["en"], "license": "MIT", "attribution": "test",
                "recommend_min_ram_bytes": threshold, "engine": engine, "files": [file.clone()]
            })
        };
        let manifest = ModelManifest::parse(
            &serde_json::json!({"version": 1, "models": [
                model("stt-lite", "lite", 0, &stt),
                model("stt-high", "high", 12_000_000_000, &stt),
                model("tts-lite", "lite", 0, &tts),
                model("tts-high", "high", 12_000_000_000, &tts),
            ]})
            .to_string(),
        )
        .unwrap();
        let pick = |kind, measured: &[Measurement]| {
            recommend_for(&manifest, kind, 4_000_000_000, measured).map(|e| e.id().to_string())
        };
        // No measurements: each kind falls back to its own RAM rule.
        assert_eq!(pick(ModelKind::Stt, &[]).as_deref(), Some("stt-lite"));
        assert_eq!(pick(ModelKind::Tts, &[]).as_deref(), Some("tts-lite"));
        // A measurement counts only for its own kind.
        let fast_tts = [measurement("tts-high", 1000, 3000)];
        assert_eq!(pick(ModelKind::Stt, &fast_tts).as_deref(), Some("stt-lite"));
        assert_eq!(pick(ModelKind::Tts, &fast_tts).as_deref(), Some("tts-high"));
        let fast_stt = [measurement("stt-high", 1000, 3000)];
        assert_eq!(pick(ModelKind::Stt, &fast_stt).as_deref(), Some("stt-high"));
        assert_eq!(pick(ModelKind::Tts, &fast_stt).as_deref(), Some("tts-lite"));
        assert_eq!(
            recommend(&manifest, 4_000_000_000, &fast_stt).map(|e| e.id().as_str()),
            Some("stt-high")
        );
    }
}
