#![cfg(feature = "bench")]

use std::{fs, path::Path};
use wispr_core::{
    bench::{load_clips, read_wav},
    CoreError,
};

fn wav(channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(
        &(36u32 + u32::try_from(data.len()).expect("small test data")).to_le_bytes(),
    );
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(
        &u32::try_from(data.len())
            .expect("small test data")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(data);
    bytes
}

fn invalid_wav(bytes: &[u8]) -> bool {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("x.wav");
    fs::write(&path, bytes).expect("write test wav");
    matches!(read_wav(path), Err(CoreError::InvalidAudio))
}

#[test]
fn committed_clip_set_matches_manifest_and_duration_classes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/clips");
    let clips = load_clips(&root).expect("load committed clips");
    assert_eq!(clips.len(), 20);
    let mut counts = [0usize; 5];
    let mut total_bytes = 0u64;
    for clip in &clips {
        let path = root.join(clip.file.as_str());
        let samples = read_wav(&path).expect("valid committed wav");
        let duration = samples.len() as f64 / 16_000.0;
        assert!(
            (duration - clip.duration_s).abs() <= 0.02,
            "{} duration mismatch",
            clip.file.as_str()
        );
        let class = match clip.duration_s {
            3.0..=10.0 if clip.text.is_empty() => 4,
            3.0..=10.0 => 0,
            25.0..=35.0 => 1,
            85.0..=95.0 => 2,
            115.0..=120.0 => 3,
            _ => panic!("unexpected duration {}", clip.duration_s),
        };
        counts[class] += 1;
        total_bytes += fs::metadata(path).expect("wav metadata").len();
    }
    assert_eq!(counts, [10, 6, 2, 1, 1]);
    assert!(total_bytes < 40 * 1024 * 1024);
}

#[test]
fn rejects_malformed_and_unsupported_wavs() {
    assert!(invalid_wav(b"RIFF"));
    let mut beyond_end = wav(1, 16_000, &[0, 0]);
    beyond_end[40..44].copy_from_slice(&100u32.to_le_bytes());
    assert!(invalid_wav(&beyond_end));
    assert!(invalid_wav(&wav(1, 16_000, &[0])));
    assert!(invalid_wav(&wav(2, 16_000, &[0, 0, 0, 0])));
    assert!(invalid_wav(&wav(1, 8_000, &[0, 0])));
}

#[test]
fn rejects_unsafe_clip_manifests() {
    let load = |json: &str| {
        let dir = tempfile::tempdir().expect("create temp dir");
        fs::write(dir.path().join("manifest.json"), json).expect("write manifest");
        load_clips(dir.path())
    };
    let clip = |file: &str, duration: &str| {
        format!(
            r#"[{{"file":"{file}","duration_s":{duration},"text":"","condition":"","license":"","source":""}}]"#
        )
    };
    assert!(load(&clip("a.wav", "1.5")).is_ok());
    for json in [
        "[]".to_owned(),
        clip("../a.wav", "1.5"),
        clip("a.wav", "0"),
        clip("a.wav", "-1"),
        " ".repeat(1024 * 1024 + 1),
    ] {
        assert!(matches!(load(&json), Err(CoreError::InvalidManifest(_))));
    }
}
