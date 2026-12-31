use std::{
    env, fs,
    io::{self, Write},
    num::NonZeroU8,
    path::PathBuf,
    process,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use wispr_core::{
    audio::AudioBuffer,
    bench::{
        load_clips, read_wav,
        report::{
            nearest_rank, peak_rss_mb, total_wer, ClipResult, PassResult, Report, Summary,
            MEDIUM_P95_LIMIT_MS, PEAK_RSS_LIMIT_MB, SHERPA_VERSION, WER_LIMIT,
        },
        wer::word_errors,
    },
    manifest::{Engine, ModelId, ModelManifest},
    sherpa::SherpaTranscriber,
    store::ModelStore,
    tinyasr_stt::TinyAsrTranscriber,
    transcribe::{Session, Transcriber},
    CoreError,
};

struct Options {
    model: String,
    threads: NonZeroU8,
    clips: PathBuf,
    models_root: PathBuf,
    device: String,
    repeat: u8,
    out: Option<PathBuf>,
}

fn usage_error(message: &str) -> ! {
    eprintln!("{message}\nusage: wispr-bench --model <id> --device <name> [--threads 1-16] [--clips <dir>] [--models-root <dir>] [--repeat 1-20] [--out <file>]");
    process::exit(2)
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Options {
    let mut options = Options {
        model: String::new(),
        threads: NonZeroU8::MIN.saturating_add(3),
        clips: PathBuf::from("bench/clips"),
        models_root: env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".cache/wispr-free"),
        device: String::new(),
        repeat: 3,
        out: None,
    };
    let mut args = args.into_iter();
    while let Some(option) = args.next() {
        if !matches!(
            option.as_str(),
            "--model"
                | "--threads"
                | "--clips"
                | "--models-root"
                | "--device"
                | "--repeat"
                | "--out"
        ) {
            usage_error(&format!("unknown option: {option}"));
        }
        let next = args
            .next()
            .unwrap_or_else(|| usage_error(&format!("missing value for {option}")));
        match option.as_str() {
            "--model" => options.model = next,
            "--threads" => {
                options.threads = next
                    .parse()
                    .ok()
                    .filter(|n: &NonZeroU8| n.get() <= 16)
                    .unwrap_or_else(|| usage_error("--threads must be an integer from 1 to 16"))
            }
            "--clips" => options.clips = PathBuf::from(next),
            "--models-root" => options.models_root = PathBuf::from(next),
            "--device" => options.device = next,
            "--repeat" => {
                options.repeat = next
                    .parse()
                    .ok()
                    .filter(|n| (1..=20).contains(n))
                    .unwrap_or_else(|| usage_error("--repeat must be an integer from 1 to 20"))
            }
            "--out" => options.out = Some(PathBuf::from(next)),
            _ => usage_error(&format!("unknown option: {option}")),
        }
    }
    if options.model.is_empty() {
        usage_error("--model is required");
    }
    if options.device.is_empty() {
        usage_error("--device is required");
    }
    options
}

fn cpu_name() -> Option<String> {
    let info = fs::read_to_string("/proc/cpuinfo").ok()?;
    info.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if matches!(key.trim(), "model name" | "Hardware") && !value.trim().is_empty() {
            Some(value.trim().to_owned())
        } else {
            None
        }
    })
}

fn audio_buffer(samples: &[i16]) -> AudioBuffer {
    let mut audio = AudioBuffer::new();
    audio.push(samples);
    audio
}

fn run() -> wispr_core::Result<()> {
    let options = parse_args(env::args().skip(1));
    let manifest = ModelManifest::bundled()?;
    let id = ModelId::try_from(options.model.clone())?;
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id() == &id)
        .ok_or_else(|| CoreError::UnknownModel(options.model.clone()))?;
    let store = ModelStore::new(&options.models_root);
    let load_start = Instant::now();
    let is_tinyasr = matches!(entry.engine(), Engine::TinyAsr { .. });
    let transcriber: Box<dyn Transcriber> = if is_tinyasr {
        Box::new(TinyAsrTranscriber::load(&store, entry, options.threads)?)
    } else {
        Box::new(SherpaTranscriber::load(&store, entry, options.threads)?)
    };
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let session = Session::new(transcriber);
    let clips = load_clips(&options.clips)?;
    let mut results = Vec::with_capacity(clips.len());
    let mut medium_latencies = Vec::new();
    let mut all_counts = Vec::new();
    let mut noisy_counts = Vec::new();
    let mut silence_hypotheses = 0usize;

    for (index, clip) in clips.iter().enumerate() {
        let audio_path = options.clips.join(clip.file.as_str());
        let samples = read_wav(audio_path)?;
        let is_silence = clip.text.trim().is_empty();
        if index == 0 {
            match session.finish(audio_buffer(&samples)) {
                Ok(_) | Err(CoreError::NoSpeech) => {}
                Err(error) => return Err(error),
            }
        }
        let mut measurements = Vec::with_capacity(usize::from(options.repeat));
        for _ in 0..options.repeat {
            let audio = audio_buffer(&samples);
            let start = Instant::now();
            let text = match session.finish(audio) {
                Ok(text) => text,
                Err(CoreError::NoSpeech) => String::new(),
                Err(error) => return Err(error),
            };
            measurements.push((start.elapsed().as_secs_f64() * 1000.0, text));
        }
        measurements.sort_by(|left, right| left.0.total_cmp(&right.0));
        let latencies: Vec<f64> = measurements.iter().map(|(latency, _)| *latency).collect();
        let latency_ms = nearest_rank(&latencies, 50).unwrap_or(0.0);
        let hypothesis = measurements
            .get(measurements.len() / 2)
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        let (errors, words) = word_errors(&clip.text, &hypothesis);
        let wer = (words > 0).then_some(errors as f64 / words as f64);
        if clip.condition.to_lowercase().contains("noise") {
            noisy_counts.push((errors, words));
        }
        all_counts.push((errors, words));
        if is_silence && !hypothesis.is_empty() {
            silence_hypotheses += 1;
        }
        if clip.file.as_str().starts_with("medium-") {
            medium_latencies.extend(latencies.iter().copied());
        }
        let class = clip
            .file
            .as_str()
            .rsplit_once('-')
            .map(|(prefix, _)| prefix)
            .unwrap_or(clip.file.as_str())
            .to_owned();
        results.push(ClipResult {
            file: clip.file.as_str().to_owned(),
            class,
            duration_s: clip.duration_s,
            latency_ms,
            latencies_ms: latencies,
            rtf: latency_ms / 1000.0 / clip.duration_s,
            words,
            errors,
            wer,
            hypothesis,
        });
    }

    let peak_rss_mb = fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| peak_rss_mb(&status));
    let medium_p50_ms = nearest_rank(&medium_latencies, 50);
    let medium_p95_ms = nearest_rank(&medium_latencies, 95);
    let wer_total = total_wer(&all_counts);
    let wer_noisy = total_wer(&noisy_counts);
    let summary = Summary {
        device: options.device,
        cpu: cpu_name(),
        model: options.model,
        threads: options.threads.get(),
        repeat: options.repeat,
        unix_time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| CoreError::Transcription(e.to_string()))?
            .as_secs(),
        build_profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        sherpa_version: (!is_tinyasr).then_some(SHERPA_VERSION),
        load_ms,
        peak_rss_mb,
        medium_p50_ms,
        medium_p95_ms,
        wer_total,
        wer_noisy,
        silence_hypotheses,
        pass: PassResult {
            latency: medium_p95_ms.is_some_and(|value| value <= MEDIUM_P95_LIMIT_MS),
            rss: peak_rss_mb.is_some_and(|value| value <= PEAK_RSS_LIMIT_MB),
            wer: wer_total.is_some_and(|value| value <= WER_LIMIT),
        },
    };
    eprintln!(
        "{:<32} {:>8} {:>12} {:>8} {:>8}",
        "class", "duration", "latency", "rtf", "wer"
    );
    for clip in &results {
        eprintln!(
            "{:<32} {:>7.1}s {:>9.1}ms {:>8.3} {:>8}",
            clip.class,
            clip.duration_s,
            clip.latency_ms,
            clip.rtf,
            clip.wer
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "n/a".into())
        );
    }
    let report = Report {
        warmup: true,
        summary,
        clips: results,
    };
    let json = serde_json::to_vec_pretty(&report)
        .map_err(|error| CoreError::Transcription(error.to_string()))?;
    eprintln!(
        "{}",
        serde_json::to_string_pretty(&report.summary)
            .map_err(|error| CoreError::Transcription(error.to_string()))?
    );
    if let Some(path) = options.out {
        fs::write(path, json)?;
    } else {
        io::stdout().write_all(&json).map_err(CoreError::from)?;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("benchmark failed: {error}");
        process::exit(1);
    }
}
