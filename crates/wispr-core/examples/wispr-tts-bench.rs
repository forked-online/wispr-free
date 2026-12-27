//! Linux benchmark runner for TTS models (#135).
//!
//! Runs `tts_text::prepare_for_speech` + `SherpaTts` sentence-by-sentence on a cached model
//! directory, reporting load time, time-to-first-audio (TTFA), total synthesis time, audio
//! duration, RTF, and `VmHWM` peak RAM.

use std::env;
use std::fs;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::time::Instant;
use wispr_core::manifest::{ModelEntry, ModelId};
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

fn build_local_entry(family: &str, dir: &Path) -> Result<ModelEntry, String> {
    let (id, engine, files): (&str, serde_json::Value, &[&str]) = match family {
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
            &[
                "duration_predictor.int8.onnx",
                "text_encoder.int8.onnx",
                "vector_estimator.int8.onnx",
                "vocoder.int8.onnx",
                "tts.json",
                "unicode_indexer.bin",
                "voice.bin",
            ],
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
            &[
                "model.int8.onnx",
                "voices.bin",
                "tokens.txt",
                "lexicon-us-en.txt",
            ],
        ),
        other => {
            return Err(format!(
                "unsupported family {other} (use supertonic or kokoro)"
            ))
        }
    };
    let mut file_entries = Vec::new();
    for name in files {
        let meta = fs::metadata(dir.join(name))
            .map_err(|e| format!("missing {}: {e}", dir.join(name).display()))?;
        file_entries.push(serde_json::json!({
            "name": name,
            "url": format!("https://huggingface.co/local/bench/resolve/0123456789abcdef0123456789abcdef01234567/{name}"),
            "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "size_bytes": meta.len()
        }));
    }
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

    let entry = build_local_entry(family, &model_dir)?;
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
    let _id: &ModelId = entry.id();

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
