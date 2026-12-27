//! Linux benchmark runner for TTS models (#135).
//!
//! Runs `tts_text::prepare_for_speech` + `SherpaTts` sentence-by-sentence on a cached model
//! directory, reporting load time, time-to-first-audio (TTFA), total synthesis time, audio
//! duration, RTF, and `VmHWM` peak RAM.

use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::Read;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::time::Instant;
use wispr_core::manifest::ModelEntry;
use wispr_core::sherpa_tts::{f32_to_pcm16_le, SherpaTts, TtsSynthesizer};
use wispr_core::store::ModelStore;
use wispr_core::tts_text::prepare_for_speech;

const SAMPLE_AGENT_REPLY: &str = "## Summary\n\
- **PR #131** passed all checks on Linux.\n\
- Check `EngineHolder` in /home/vixyz/Workspace/wispr-free/crates/wispr-core/src/sherpa.rs:\n\
```rust\n\
let x = 1;\n\
let y = 2;\n\
```\n\
- Release v0.1.0 hit 0.04 RTF with 85% accuracy.\n\
- Next step: verify the build on your phone before merging to main.";

fn vm_hwm_mb() -> Option<f64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb: f64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024.0);
        }
    }
    None
}

/// `(name, size in bytes, sha256)`
type PinnedFile = (&'static str, u64, &'static str);

// Pinned in docs/agent-context/plans/2026-12-27-on-device-tts.md.
const SUPERTONIC_REPO: &str = "csukuangfj2/sherpa-onnx-supertonic-tts-int8-2026-03-06/resolve/5dec5897b86e2b293790eedb5e1f561a3295651f";
const SUPERTONIC_FILES: &[PinnedFile] = &[
    (
        "duration_predictor.int8.onnx",
        1_521_526,
        "6d556b3691165c364be91dc0bd894656b5949f5acd2750d8ec2f954010845011",
    ),
    (
        "text_encoder.int8.onnx",
        27_431_318,
        "dd5f535ed629f7df86071043e15f541ce1b2ab7f1bdbce4c7892b307bca79fa3",
    ),
    (
        "vector_estimator.int8.onnx",
        40_686_657,
        "9cce89801068dc998719fbc91777f99f3f4d16ee36592281f8703f32e305daa2",
    ),
    (
        "vocoder.int8.onnx",
        25_977_132,
        "db99c36fb871fbfb128b903662995f2e22213e875f2434f319f8d10ee0f10e90",
    ),
    (
        "tts.json",
        8_699,
        "ee531d9af9b80438a2ed703e22155ee6c83b12595ab22fd3bb6de94c7502fe96",
    ),
    (
        "unicode_indexer.bin",
        262_144,
        "06557ec23778a2c67130a99e28f5f550b9598fc1f04049cbb35d864549913154",
    ),
    (
        "voice.bin",
        517_168,
        "12e0919ffc641ff20858026a4c655fbd9e5c414800bb1b756c9d4011e2536325",
    ),
];
const KOKORO_REPO: &str =
    "csukuangfj/kokoro-int8-multi-lang-v1_0/resolve/d384ef19c482b7ada4a247f3441a652c9c3a7c87";
const KOKORO_FILES: &[PinnedFile] = &[
    (
        "model.int8.onnx",
        114_260_535,
        "6bd8278f9da7ef00b4efba1478b05a8d284187dc3de441685ffe23e96c13ec61",
    ),
    (
        "voices.bin",
        28_200_960,
        "1c5a5b983d3d50d8586d437a51f3faa2da7919ce76a013c081e65671a3447c29",
    ),
    (
        "tokens.txt",
        687,
        "6ebb6bb288f20f3ae8d004d3c2ca27697da27c037d75e81a60e2a6a663f95425",
    ),
    (
        "lexicon-us-en.txt",
        5_956_885,
        "7daaab53a181be9885b853a8582bf1838186317e5dadacbcef9c426d6fa0da14",
    ),
];

fn build_pinned_entry(family: &str) -> Result<ModelEntry, String> {
    let (id, engine, repo, files): (&str, serde_json::Value, &str, &[PinnedFile]) = match family {
        "supertonic" => (
            "bench-supertonic",
            serde_json::json!({
                "type": "supertonic",
                "duration_predictor": "duration_predictor.int8.onnx",
                "text_encoder": "text_encoder.int8.onnx",
                "vector_estimator": "vector_estimator.int8.onnx",
                "vocoder": "vocoder.int8.onnx",
                "tts_json": "tts.json",
                "unicode_indexer": "unicode_indexer.bin",
                "voice_style": "voice.bin"
            }),
            SUPERTONIC_REPO,
            SUPERTONIC_FILES,
        ),
        "kokoro" => (
            "bench-kokoro",
            serde_json::json!({
                "type": "kokoro",
                "model": "model.int8.onnx",
                "voices": "voices.bin",
                "tokens": "tokens.txt",
                "lexicon": "lexicon-us-en.txt"
            }),
            KOKORO_REPO,
            KOKORO_FILES,
        ),
        other => {
            return Err(format!(
                "unsupported family {other} (use supertonic or kokoro)"
            ))
        }
    };
    let file_entries: Vec<serde_json::Value> = files
        .iter()
        .map(|(name, size_bytes, sha256)| {
            serde_json::json!({
                "name": name,
                "url": format!("https://huggingface.co/{repo}/{name}"),
                "sha256": sha256,
                "size_bytes": size_bytes
            })
        })
        .collect();
    let json = serde_json::json!({
        "id": id,
        "tier": "standard",
        "languages": ["en"],
        "license": "MIT",
        "attribution": "local bench",
        "recommend_min_ram_bytes": null,
        "engine": engine,
        "files": file_entries
    });
    ModelEntry::parse(&json.to_string()).map_err(|e| e.to_string())
}

/// `SherpaTts::load` checks sizes only, so a cached file with the right size is hashed here.
fn verify_hashes(entry: &ModelEntry, dir: &Path) -> Result<(), String> {
    for file in entry.files() {
        let name = file.name().as_str();
        let error = |e: std::io::Error| format!("read {name}: {e}");
        let mut reader = fs::File::open(dir.join(name)).map_err(error)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = reader.read(&mut buffer).map_err(error)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        let actual: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual != file.sha256().as_str() {
            return Err(format!("{name} is not the pinned file (sha256 {actual})"));
        }
    }
    Ok(())
}

fn write_wav(path: &Path, pcm16: &[u8], sample_rate: u32) -> std::io::Result<()> {
    let data_len = u32::try_from(pcm16.len()).unwrap_or(u32::MAX);
    let mut wav = Vec::with_capacity(44 + pcm16.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32.saturating_add(data_len)).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate.saturating_mul(2)).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm16);
    fs::write(path, wav)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        return Err(
            "usage: wispr-tts-bench <supertonic|kokoro> <model_dir> [threads] [out.wav]".into(),
        );
    }
    let family = &args[1];
    let model_dir = PathBuf::from(&args[2]);
    let threads = args
        .get(3)
        .and_then(|s| s.parse::<u8>().ok())
        .and_then(NonZeroU8::new)
        .unwrap_or_else(|| NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN));
    let out_wav = args.get(4).map(PathBuf::from);

    let entry = build_pinned_entry(family)?;
    // ModelStore expects `<root>/models/<id>/…`; create a temporary root with hardlinks/copies
    // or require `<model_dir>` already inside a temp symlink? ModelStore rejects symlinks on the
    // model dir itself, so create a real model directory with symlinked files or link into temp.
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let store = ModelStore::new(temp.path());
    let dest = store.model_dir(entry.id());
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    for file in entry.files() {
        let src = model_dir.join(file.name().as_str());
        let dst = dest.join(file.name().as_str());
        if fs::hard_link(&src, &dst).is_err() {
            fs::copy(&src, &dst).map_err(|e| format!("copy {}: {e}", file.name().as_str()))?;
        }
    }
    // Missing or truncated files are left for the size check in `SherpaTts::load` to refuse.
    if store.is_installed(&entry) {
        verify_hashes(&entry, &dest)?;
    }

    let sentences = prepare_for_speech(SAMPLE_AGENT_REPLY, true);
    let t0 = Instant::now();
    let tts = SherpaTts::load(&store, &entry, threads).map_err(|e| e.to_string())?;
    let load_ms = t0.elapsed().as_millis();

    let synth_start = Instant::now();
    let mut ttfa_ms = None;
    let mut all_samples = Vec::new();
    for sentence in &sentences {
        let chunk = tts
            .synthesize(sentence, 1.0, 0)
            .map_err(|e| e.to_string())?;
        if ttfa_ms.is_none() && !chunk.is_empty() {
            ttfa_ms = Some(synth_start.elapsed().as_millis());
        }
        all_samples.extend_from_slice(&chunk);
    }
    let synth_ms = synth_start.elapsed().as_millis();
    let audio_ms = (all_samples.len() as f64 / f64::from(tts.sample_rate())) * 1000.0;
    let rtf = (synth_ms as f64) / audio_ms.max(1.0);
    let peak_mb = vm_hwm_mb().unwrap_or(-1.0);

    if let Some(wav_path) = out_wav {
        let pcm16 = f32_to_pcm16_le(&all_samples);
        write_wav(&wav_path, &pcm16, tts.sample_rate()).map_err(|e| e.to_string())?;
    }

    println!(
        "family={family} sentences={} sr={} speakers={} load_ms={load_ms} ttfa_ms={} synth_ms={synth_ms} audio_ms={audio_ms:.0} rtf={rtf:.3} peak_rss_mb={peak_mb:.1}",
        sentences.len(),
        tts.sample_rate(),
        tts.num_speakers(),
        ttfa_ms.unwrap_or(0),
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("wispr-tts-bench: {error}");
        std::process::exit(1);
    }
}
