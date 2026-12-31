//! On-device text-to-speech through `sherpa-onnx` (`OfflineTts`, #135).
//! Supports Supertonic and Kokoro models already compiled into `sherpa-onnx 2.0.4`.

use crate::kokoro_lexicon::KokoroLexicon;
use crate::manifest::{Engine, ModelEntry, ModelKind};
use crate::store::ModelStore;
use crate::supertonic_text::SupertonicIndexer;
use crate::tts_prefs::{MAX_SPEED, MIN_SPEED};
use crate::tts_speakers::check_voice;
use crate::{CoreError, Result};
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig,
    OfflineTtsModelConfig, OfflineTtsSupertonicModelConfig,
};
use std::collections::HashMap;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};

/// One offline TTS engine.
pub trait TtsSynthesizer {
    fn sample_rate(&self) -> u32;
    fn num_speakers(&self) -> u32;
    fn synthesize(&self, text: &str, speed: f32, sid: i32) -> Result<Vec<f32>>;
}

/// Runs a downloaded TTS model on the CPU through `sherpa-onnx`.
pub struct SherpaTts {
    tts: OfflineTts,
    model_id: String,
    front_end: FrontEnd,
    sample_rate: u32,
    num_speakers: u32,
}

/// What turns text into the engine's input. The library logs words and sentences when it can't read
/// them, which on a phone puts them into logcat, so it must not see text it could fail on.
enum FrontEnd {
    /// Gets phonemes instead of text: the library would log every word the lexicon lacks.
    Kokoro(KokoroLexicon),
    /// Gets only characters the voice knows.
    Supertonic(SupertonicIndexer),
}

impl SherpaTts {
    pub fn load(store: &ModelStore, entry: &ModelEntry, threads: NonZeroU8) -> Result<Self> {
        if entry.kind() != ModelKind::Tts {
            return Err(CoreError::WrongModelKind);
        }
        // sherpa-onnx can abort the process on a missing or truncated file, so check first.
        if !store.is_installed(entry) {
            return Err(CoreError::ModelNotInstalled(entry.id().to_string()));
        }
        let dir = store.model_dir(entry.id());
        let config = build_tts_config(&dir, entry.engine(), threads)?;
        let front_end = match entry.engine() {
            Engine::Kokoro { lexicon, .. } => {
                FrontEnd::Kokoro(KokoroLexicon::load(&dir.join(lexicon.as_str()))?)
            }
            Engine::Supertonic {
                unicode_indexer,
                voice_style,
                ..
            } => {
                check_voice(&dir.join(voice_style.as_str()))?;
                FrontEnd::Supertonic(SupertonicIndexer::load(
                    &dir.join(unicode_indexer.as_str()),
                )?)
            }
            _ => return Err(CoreError::WrongModelKind),
        };
        let tts = OfflineTts::create(&config).ok_or_else(|| {
            CoreError::Synthesis(format!(
                "could not create synthesizer for model {}",
                entry.id()
            ))
        })?;
        let sample_rate = u32::try_from(tts.sample_rate())
            .ok()
            .filter(|&sr| sr > 0)
            .ok_or_else(|| CoreError::Synthesis("invalid sample rate from TTS engine".into()))?;
        let num_speakers = u32::try_from(tts.num_speakers().max(1)).unwrap_or(1);
        let loaded = Self {
            tts,
            model_id: entry.id().to_string(),
            front_end,
            sample_rate,
            num_speakers,
        };
        // Files that don't fit together fail only when something is read, and Supertonic then logs
        // the sentence or ends the process. So the first sentence is not the user's.
        if matches!(loaded.front_end, FrontEnd::Supertonic(_))
            && loaded.synthesize("hi", 1.0, 0)?.is_empty()
        {
            return Err(CoreError::Synthesis(format!(
                "model {} makes no sound",
                loaded.model_id
            )));
        }
        Ok(loaded)
    }

    pub fn model_id(&self) -> &str {
        &self.model_id
    }
}

impl TtsSynthesizer for SherpaTts {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn num_speakers(&self) -> u32 {
        self.num_speakers
    }

    fn synthesize(&self, text: &str, speed: f32, sid: i32) -> Result<Vec<f32>> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if trimmed.contains('\0') {
            return Err(CoreError::Synthesis("text contains a NUL byte".into()));
        }
        if !speed.is_finite() || !(MIN_SPEED..=MAX_SPEED).contains(&speed) {
            return Err(CoreError::InvalidTtsSettings(format!(
                "speed must be between {MIN_SPEED} and {MAX_SPEED}"
            )));
        }
        let max_sid = i32::try_from(self.num_speakers).unwrap_or(i32::MAX) - 1;
        let clamped_sid = sid.clamp(0, max_sid.max(0));

        let mut gen_config = GenerationConfig {
            speed,
            sid: clamped_sid,
            ..GenerationConfig::default()
        };
        let spoken = match &self.front_end {
            FrontEnd::Kokoro(lexicon) => {
                let phonemes = lexicon.phonemes(trimmed);
                if phonemes.is_empty() {
                    return Ok(Vec::new());
                }
                gen_config.phoneme_codepoints = Some(vec![phonemes]);
                String::new()
            }
            FrontEnd::Supertonic(indexer) => {
                let known = indexer.speakable(trimmed);
                if known.is_empty() {
                    return Ok(Vec::new());
                }
                let mut extra = HashMap::new();
                extra.insert("lang".to_owned(), serde_json::json!("en"));
                gen_config.extra = Some(extra);
                gen_config.num_steps = 5;
                known
            }
        };
        let audio = self
            .tts
            .generate_with_config(&spoken, &gen_config, None::<fn(&[f32], f32) -> bool>)
            .ok_or_else(|| {
                CoreError::Synthesis(format!("synthesis failed for model {}", self.model_id))
            })?;
        Ok(audio.samples().to_vec())
    }
}

/// Converts normalized `[-1.0, 1.0]` mono float samples to little-endian 16-bit PCM bytes.
pub fn f32_to_pcm16_le(samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len().saturating_mul(2));
    for &sample in samples {
        let clamped = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let scaled = (clamped * f32::from(i16::MAX)).round();
        #[allow(clippy::cast_possible_truncation)]
        let pcm = scaled as i16;
        bytes.extend_from_slice(&pcm.to_le_bytes());
    }
    bytes
}

fn model_path(dir: &Path, filename: &str) -> Result<String> {
    let path: PathBuf = dir.join(filename);
    let text = path
        .to_str()
        .ok_or_else(|| CoreError::Synthesis("model path is not valid UTF-8".into()))?;
    if text.contains('\0') {
        return Err(CoreError::Synthesis(
            "model path contains a NUL byte".into(),
        ));
    }
    Ok(text.to_owned())
}

fn build_tts_config(dir: &Path, engine: &Engine, threads: NonZeroU8) -> Result<OfflineTtsConfig> {
    let mut model = OfflineTtsModelConfig {
        num_threads: i32::from(threads.get()),
        provider: Some("cpu".into()),
        debug: false,
        ..OfflineTtsModelConfig::default()
    };
    match engine {
        Engine::Supertonic {
            duration_predictor,
            text_encoder,
            vector_estimator,
            vocoder,
            tts_json,
            unicode_indexer,
            voice_style,
        } => {
            model.supertonic = OfflineTtsSupertonicModelConfig {
                duration_predictor: Some(model_path(dir, duration_predictor.as_str())?),
                text_encoder: Some(model_path(dir, text_encoder.as_str())?),
                vector_estimator: Some(model_path(dir, vector_estimator.as_str())?),
                vocoder: Some(model_path(dir, vocoder.as_str())?),
                tts_json: Some(model_path(dir, tts_json.as_str())?),
                unicode_indexer: Some(model_path(dir, unicode_indexer.as_str())?),
                voice_style: Some(model_path(dir, voice_style.as_str())?),
            };
        }
        Engine::Kokoro {
            model: model_file,
            voices,
            tokens,
            lexicon: _,
        } => {
            model.kokoro = OfflineTtsKokoroModelConfig {
                model: Some(model_path(dir, model_file.as_str())?),
                voices: Some(model_path(dir, voices.as_str())?),
                tokens: Some(model_path(dir, tokens.as_str())?),
                // No `lexicon`: `KokoroLexicon` replaces it, and loading it twice costs memory.
                // Do not set `lang` or `data_dir`: deprecated and ignored in sherpa-onnx >= 2.0.
                ..OfflineTtsKokoroModelConfig::default()
            };
        }
        Engine::NemoTransducer { .. }
        | Engine::MoonshineV2 { .. }
        | Engine::NemoCtc { .. }
        | Engine::OmnilingualCtc { .. }
        | Engine::Whisper { .. }
        | Engine::TinyAsr { .. } => return Err(CoreError::WrongModelKind),
    }
    Ok(OfflineTtsConfig {
        model,
        max_num_sentences: 1,
        ..OfflineTtsConfig::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ModelManifest, SafeFileName};

    fn name(value: &str) -> SafeFileName {
        value.to_owned().try_into().unwrap()
    }

    #[test]
    fn supertonic_config_maps_all_seven_files() {
        let engine = Engine::Supertonic {
            duration_predictor: name("duration_predictor.int8.onnx"),
            text_encoder: name("text_encoder.int8.onnx"),
            vector_estimator: name("vector_estimator.int8.onnx"),
            vocoder: name("vocoder.int8.onnx"),
            tts_json: name("tts.json"),
            unicode_indexer: name("unicode_indexer.bin"),
            voice_style: name("voice.bin"),
        };
        let cfg = build_tts_config(
            Path::new("/models/sup"),
            &engine,
            NonZeroU8::new(4).unwrap(),
        )
        .unwrap();
        assert_eq!(
            cfg.model.supertonic.duration_predictor.as_deref(),
            Some("/models/sup/duration_predictor.int8.onnx")
        );
        assert_eq!(
            cfg.model.supertonic.voice_style.as_deref(),
            Some("/models/sup/voice.bin")
        );
        assert_eq!(cfg.model.num_threads, 4);
        assert_eq!(cfg.model.provider.as_deref(), Some("cpu"));
        assert!(!cfg.model.debug);
    }

    #[test]
    fn kokoro_config_maps_files_without_deprecated_lang_or_data_dir() {
        let engine = Engine::Kokoro {
            model: name("model.int8.onnx"),
            voices: name("voices.bin"),
            tokens: name("tokens.txt"),
            lexicon: name("lexicon-us-en.txt"),
        };
        let cfg = build_tts_config(
            Path::new("/models/kok"),
            &engine,
            NonZeroU8::new(2).unwrap(),
        )
        .unwrap();
        assert_eq!(
            cfg.model.kokoro.model.as_deref(),
            Some("/models/kok/model.int8.onnx")
        );
        assert_eq!(
            cfg.model.kokoro.lexicon, None,
            "with a lexicon the library would look words up, and log them"
        );
        assert_eq!(cfg.model.kokoro.lang, None);
        assert_eq!(cfg.model.kokoro.data_dir, None);
        assert_eq!(cfg.model.num_threads, 2);
    }

    #[test]
    fn rejects_stt_engine_and_missing_tts_files_before_native_load() {
        let manifest = ModelManifest::parse(
            r#"{"version":1,"models":[
                {"id":"stt","tier":"lite","languages":["en"],"license":"MIT","attribution":"t","recommend_min_ram_bytes":0,
                 "engine":{"type":"nemo-ctc","model":"m.bin","tokens":"t.txt"},
                 "files":[
                    {"name":"m.bin","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/m.bin","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4},
                    {"name":"t.txt","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/t.txt","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4}
                 ]},
                {"id":"kok","tier":"high","languages":["en"],"license":"Apache-2.0","attribution":"t","recommend_min_ram_bytes":null,
                 "engine":{"type":"kokoro","model":"m.bin","voices":"v.bin","tokens":"t.txt","lexicon":"l.txt"},
                 "files":[
                    {"name":"m.bin","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/m.bin","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4},
                    {"name":"v.bin","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/v.bin","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4},
                    {"name":"t.txt","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/t.txt","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4},
                    {"name":"l.txt","url":"https://huggingface.co/a/b/resolve/0123456789abcdef0123456789abcdef01234567/l.txt","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":4}
                 ]}
            ]}"#,
        )
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let store = ModelStore::new(root.path());
        assert!(matches!(
            SherpaTts::load(&store, &manifest.models()[0], NonZeroU8::new(1).unwrap()),
            Err(CoreError::WrongModelKind)
        ));
        assert!(matches!(
            SherpaTts::load(&store, &manifest.models()[1], NonZeroU8::new(1).unwrap()),
            Err(CoreError::ModelNotInstalled(id)) if id == "kok"
        ));

        // All files present, one of them a byte short.
        let kokoro = &manifest.models()[1];
        let dir = store.model_dir(kokoro.id());
        std::fs::create_dir_all(&dir).unwrap();
        for file in kokoro.files() {
            std::fs::write(dir.join(file.name().as_str()), b"1234").unwrap();
        }
        assert!(store.is_installed(kokoro));
        std::fs::write(dir.join("v.bin"), b"123").unwrap();
        assert!(matches!(
            SherpaTts::load(&store, kokoro, NonZeroU8::new(1).unwrap()),
            Err(CoreError::ModelNotInstalled(id)) if id == "kok"
        ));
    }

    #[test]
    fn f32_to_pcm16_clamps_and_handles_nan() {
        let bytes = f32_to_pcm16_le(&[-2.0, -1.0, 0.0, f32::NAN, 1.0, 2.0]);
        let samples: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c))
            .collect();
        assert_eq!(samples, vec![-32767, -32767, 0, 0, 32767, 32767]);
    }
}
