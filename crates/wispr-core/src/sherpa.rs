use crate::manifest::{Engine, ModelEntry, ModelKind};
use crate::store::ModelStore;
use crate::transcribe::Transcriber;
use crate::{CoreError, Result};
use sherpa_onnx::{
    OfflineMoonshineModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
    OfflineWhisperModelConfig,
};
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};

/// Runs a downloaded model on the CPU through sherpa-onnx.
pub struct SherpaTranscriber {
    recognizer: OfflineRecognizer,
    model_id: String,
}

impl SherpaTranscriber {
    pub fn load(store: &ModelStore, entry: &ModelEntry, threads: NonZeroU8) -> Result<Self> {
        if entry.kind() != ModelKind::Stt {
            return Err(CoreError::WrongModelKind);
        }
        // sherpa-onnx can end the whole process on a bad model file, so check first.
        if !store.is_installed(entry) {
            return Err(CoreError::ModelNotInstalled(entry.id().to_string()));
        }
        let dir = store.model_dir(entry.id());
        let config = build_config(&dir, entry.engine(), entry.languages(), threads)?;
        let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
            CoreError::Transcription(format!(
                "could not create recognizer for model {}",
                entry.id()
            ))
        })?;
        Ok(Self {
            recognizer,
            model_id: entry.id().to_string(),
        })
    }
}

impl Transcriber for SherpaTranscriber {
    fn transcribe(&self, samples_16k_mono: &[f32]) -> Result<String> {
        if samples_16k_mono.is_empty() {
            return Ok(String::new());
        }
        // sherpa-onnx takes the length as a C int.
        if i32::try_from(samples_16k_mono.len()).is_err() {
            return Err(CoreError::Transcription("audio is too long".into()));
        }
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(16_000, samples_16k_mono);
        self.recognizer.decode(&stream);
        stream
            .get_result()
            .map(|result| result.text)
            .ok_or_else(|| {
                CoreError::Transcription(format!(
                    "could not read recognition result for model {}",
                    self.model_id
                ))
            })
    }
}

fn model_path(dir: &Path, filename: &str) -> Result<String> {
    let path: PathBuf = dir.join(filename);
    let text = path
        .to_str()
        .ok_or_else(|| CoreError::Transcription("model path is not valid UTF-8".into()))?;
    if text.contains('\0') {
        return Err(CoreError::Transcription(
            "model path contains a NUL byte".into(),
        ));
    }
    Ok(text.to_owned())
}

fn build_config(
    dir: &Path,
    engine: &Engine,
    languages: &[String],
    threads: NonZeroU8,
) -> Result<OfflineRecognizerConfig> {
    let mut config = OfflineRecognizerConfig::default();
    let tokens = match engine {
        Engine::NemoTransducer { tokens, .. }
        | Engine::MoonshineV2 { tokens, .. }
        | Engine::NemoCtc { tokens, .. }
        | Engine::OmnilingualCtc { tokens, .. }
        | Engine::Whisper { tokens, .. } => tokens.as_str(),
        Engine::Supertonic { .. } | Engine::Kokoro { .. } => {
            return Err(CoreError::WrongModelKind);
        }
        Engine::TinyAsr { .. } => return Err(not_sherpa()),
    };
    config.model_config.tokens = Some(model_path(dir, tokens)?);
    config.model_config.num_threads = i32::from(threads.get());
    config.model_config.provider = Some("cpu".into());
    config.model_config.debug = false;
    match engine {
        Engine::NemoTransducer {
            encoder,
            decoder,
            joiner,
            ..
        } => {
            config.model_config.transducer.encoder = Some(model_path(dir, encoder.as_str())?);
            config.model_config.transducer.decoder = Some(model_path(dir, decoder.as_str())?);
            config.model_config.transducer.joiner = Some(model_path(dir, joiner.as_str())?);
            config.model_config.model_type = Some("nemo_transducer".into());
        }
        Engine::MoonshineV2 {
            encoder,
            merged_decoder,
            ..
        } => {
            config.model_config.moonshine = OfflineMoonshineModelConfig {
                encoder: Some(model_path(dir, encoder.as_str())?),
                merged_decoder: Some(model_path(dir, merged_decoder.as_str())?),
                ..OfflineMoonshineModelConfig::default()
            };
        }
        Engine::NemoCtc { model, .. } => {
            config.model_config.nemo_ctc.model = Some(model_path(dir, model.as_str())?);
        }
        Engine::OmnilingualCtc { model, .. } => {
            config.model_config.omnilingual.model = Some(model_path(dir, model.as_str())?);
        }
        Engine::Whisper {
            encoder, decoder, ..
        } => {
            config.model_config.whisper = OfflineWhisperModelConfig {
                encoder: Some(model_path(dir, encoder.as_str())?),
                decoder: Some(model_path(dir, decoder.as_str())?),
                language: Some(whisper_language(languages).to_owned()),
                task: Some("transcribe".into()),
                // 0 keeps sherpa-onnx's default: its C API turns it into -1 (v2.0.4
                // sherpa-onnx/c-api/c-api.cc:501) and offline-recognizer-whisper-impl.h:144
                // then pads 1000 frames so Whisper finds its end-of-text token.
                tail_paddings: 0,
                ..OfflineWhisperModelConfig::default()
            };
        }
        Engine::Supertonic { .. } | Engine::Kokoro { .. } => {
            return Err(CoreError::WrongModelKind);
        }
        Engine::TinyAsr { .. } => return Err(not_sherpa()),
    }
    Ok(config)
}

fn not_sherpa() -> CoreError {
    CoreError::Transcription("TinyASR models do not run in sherpa-onnx".into())
}

/// The entry's one language when its primary subtag is a 2-letter code, else "" (auto-detect).
fn whisper_language(languages: &[String]) -> &str {
    match languages {
        [only] => only
            .split('-')
            .next()
            .filter(|primary| primary.len() == 2)
            .unwrap_or(""),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_name(value: &str) -> crate::manifest::SafeFileName {
        value.to_owned().try_into().unwrap()
    }

    #[test]
    fn nemo_config_maps_all_files_and_shared_options() {
        let engine = Engine::NemoTransducer {
            encoder: file_name("encoder.int8.onnx"),
            decoder: file_name("decoder.int8.onnx"),
            joiner: file_name("joiner.int8.onnx"),
            tokens: file_name("tokens.txt"),
        };
        let config = build_config(
            Path::new("/models/parakeet"),
            &engine,
            &[],
            NonZeroU8::new(3).unwrap(),
        )
        .unwrap();
        assert_eq!(
            config.model_config.transducer.encoder.as_deref(),
            Some("/models/parakeet/encoder.int8.onnx")
        );
        assert_eq!(
            config.model_config.transducer.decoder.as_deref(),
            Some("/models/parakeet/decoder.int8.onnx")
        );
        assert_eq!(
            config.model_config.transducer.joiner.as_deref(),
            Some("/models/parakeet/joiner.int8.onnx")
        );
        assert_eq!(
            config.model_config.tokens.as_deref(),
            Some("/models/parakeet/tokens.txt")
        );
        assert_eq!(
            config.model_config.model_type.as_deref(),
            Some("nemo_transducer")
        );
        assert_eq!(config.model_config.num_threads, 3);
        assert_eq!(config.model_config.provider.as_deref(), Some("cpu"));
        assert!(!config.model_config.debug);
    }

    #[test]
    fn moonshine_config_maps_merged_decoder_and_shared_options() {
        let engine = Engine::MoonshineV2 {
            encoder: file_name("encoder_model.ort"),
            merged_decoder: file_name("decoder_model_merged.ort"),
            tokens: file_name("tokens.txt"),
        };
        let config = build_config(
            Path::new("/models/moonshine"),
            &engine,
            &[],
            NonZeroU8::new(2).unwrap(),
        )
        .unwrap();
        assert_eq!(
            config.model_config.moonshine.encoder.as_deref(),
            Some("/models/moonshine/encoder_model.ort")
        );
        assert_eq!(
            config.model_config.moonshine.merged_decoder.as_deref(),
            Some("/models/moonshine/decoder_model_merged.ort")
        );
        assert_eq!(
            config.model_config.tokens.as_deref(),
            Some("/models/moonshine/tokens.txt")
        );
        assert_eq!(config.model_config.num_threads, 2);
        assert_eq!(config.model_config.provider.as_deref(), Some("cpu"));
        assert!(!config.model_config.debug);
    }

    #[test]
    fn nemo_ctc_config_maps_model_tokens_and_shared_options() {
        let engine = Engine::NemoCtc {
            model: file_name("model.int8.onnx"),
            tokens: file_name("tokens.txt"),
        };
        let config = build_config(
            Path::new("/models/hi"),
            &engine,
            &[],
            NonZeroU8::new(4).unwrap(),
        )
        .unwrap();
        assert_eq!(
            config.model_config.nemo_ctc.model.as_deref(),
            Some("/models/hi/model.int8.onnx")
        );
        assert_eq!(
            config.model_config.tokens.as_deref(),
            Some("/models/hi/tokens.txt")
        );
        assert_eq!(config.model_config.omnilingual.model, None);
        assert_eq!(config.model_config.transducer.encoder, None);
        assert_eq!(config.model_config.num_threads, 4);
        assert_eq!(config.model_config.provider.as_deref(), Some("cpu"));
        assert!(!config.model_config.debug);
    }

    #[test]
    fn omnilingual_config_maps_model_tokens_and_shared_options() {
        let engine = Engine::OmnilingualCtc {
            model: file_name("model.int8.onnx"),
            tokens: file_name("tokens.txt"),
        };
        let config = build_config(
            Path::new("/models/omni"),
            &engine,
            &[],
            NonZeroU8::new(1).unwrap(),
        )
        .unwrap();
        assert_eq!(
            config.model_config.omnilingual.model.as_deref(),
            Some("/models/omni/model.int8.onnx")
        );
        assert_eq!(
            config.model_config.tokens.as_deref(),
            Some("/models/omni/tokens.txt")
        );
        assert_eq!(config.model_config.nemo_ctc.model, None);
        assert_eq!(config.model_config.num_threads, 1);
        assert_eq!(config.model_config.provider.as_deref(), Some("cpu"));
        assert!(!config.model_config.debug);
    }

    #[test]
    fn a_tinyasr_model_is_refused_before_native_load() {
        let engine = Engine::TinyAsr {
            model: file_name("fr-de.tzf.gz"),
            vad: file_name("silero_vad.onnx.gz"),
            lid: None,
        };
        assert!(matches!(
            build_config(Path::new("/models/x"), &engine, &[], NonZeroU8::MIN),
            Err(CoreError::Transcription(message)) if message.contains("TinyASR")
        ));
    }

    fn whisper_config(languages: &[&str]) -> OfflineRecognizerConfig {
        let engine = Engine::Whisper {
            encoder: file_name("tiny.en-encoder.int8.onnx"),
            decoder: file_name("tiny.en-decoder.int8.onnx"),
            tokens: file_name("tiny.en-tokens.txt"),
        };
        let languages: Vec<String> = languages.iter().map(|tag| (*tag).to_owned()).collect();
        build_config(
            Path::new("/models/whisper"),
            &engine,
            &languages,
            NonZeroU8::new(2).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn whisper_config_maps_files_task_and_shared_options() {
        let config = whisper_config(&["en"]);
        let whisper = &config.model_config.whisper;
        assert_eq!(
            whisper.encoder.as_deref(),
            Some("/models/whisper/tiny.en-encoder.int8.onnx")
        );
        assert_eq!(
            whisper.decoder.as_deref(),
            Some("/models/whisper/tiny.en-decoder.int8.onnx")
        );
        assert_eq!(
            config.model_config.tokens.as_deref(),
            Some("/models/whisper/tiny.en-tokens.txt")
        );
        assert_eq!(whisper.task.as_deref(), Some("transcribe"));
        assert_eq!(whisper.tail_paddings, 0);
        assert_eq!(config.model_config.transducer.encoder, None);
        assert_eq!(config.model_config.num_threads, 2);
        assert_eq!(config.model_config.provider.as_deref(), Some("cpu"));
        assert!(!config.model_config.debug);
    }

    #[test]
    fn whisper_language_is_a_single_two_letter_primary_tag_else_auto() {
        for (languages, expected) in [
            (&["en"][..], "en"),
            (&["en-US"][..], "en"),
            (&["de"][..], "de"),
            (&["und"][..], ""),
            (&["yue"][..], ""),
            (&["en", "de"][..], ""),
            (&[][..], ""),
        ] {
            assert_eq!(
                whisper_config(languages)
                    .model_config
                    .whisper
                    .language
                    .as_deref(),
                Some(expected),
                "{languages:?}"
            );
        }
    }

    #[test]
    fn rejects_non_utf8_model_paths() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/models/\xff"));
        assert!(matches!(
            model_path(path, "tokens.txt"),
            Err(CoreError::Transcription(message)) if message.contains("UTF-8")
        ));
    }

    #[test]
    fn rejects_nul_in_model_paths() {
        assert!(matches!(
            model_path(Path::new("/models\0unsafe"), "tokens.txt"),
            Err(CoreError::Transcription(message)) if message.contains("NUL")
        ));
    }

    #[test]
    fn truncated_manifest_file_is_rejected_before_native_load() {
        let manifest = crate::manifest::ModelManifest::parse(
        r#"{"version":1,"models":[{"id":"test-model","tier":"lite","languages":["en"],"license":"MIT","attribution":"test","recommend_min_ram_bytes":0,"engine":{"type":"nemo-transducer","encoder":"encoder.onnx","decoder":"decoder.onnx","joiner":"joiner.onnx","tokens":"tokens.txt"},"files":[{"name":"encoder.onnx","url":"https://huggingface.co/test/model/resolve/0123456789012345678901234567890123456789/encoder.onnx","sha256":"0000000000000000000000000000000000000000000000000000000000000000","size_bytes":4},{"name":"decoder.onnx","url":"https://huggingface.co/test/model/resolve/0123456789012345678901234567890123456789/decoder.onnx","sha256":"0000000000000000000000000000000000000000000000000000000000000000","size_bytes":4},{"name":"joiner.onnx","url":"https://huggingface.co/test/model/resolve/0123456789012345678901234567890123456789/joiner.onnx","sha256":"0000000000000000000000000000000000000000000000000000000000000000","size_bytes":4},{"name":"tokens.txt","url":"https://huggingface.co/test/model/resolve/0123456789012345678901234567890123456789/tokens.txt","sha256":"0000000000000000000000000000000000000000000000000000000000000000","size_bytes":4}]}]}"#,
    )
    .expect("test manifest is valid");
        let entry = &manifest.models()[0];
        let root = tempfile::tempdir().unwrap();
        let store = ModelStore::new(root.path());
        let dir = store.model_dir(entry.id());
        std::fs::create_dir_all(&dir).unwrap();
        for file in entry.files() {
            let size: usize = if file.name().as_str() == "decoder.onnx" {
                3
            } else {
                4
            };
            std::fs::write(dir.join(file.name().as_str()), vec![0; size]).unwrap();
        }
        assert!(matches!(
            SherpaTranscriber::load(&store, entry, NonZeroU8::new(1).unwrap()),
            Err(CoreError::ModelNotInstalled(id)) if id == "test-model"
        ));
    }
}
