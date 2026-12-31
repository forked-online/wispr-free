//! Telegram's TinyASR (#147): a pure-Rust recognizer for small packs of a few languages each.
use crate::manifest::{Engine, ModelEntry, ModelKind};
use crate::store::ModelStore;
use crate::transcribe::Transcriber;
use crate::{CoreError, Result};
use flate2::bufread::GzDecoder;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::num::NonZeroU8;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use tinyasr::lid;

/// Limits on the unzipped files, several times the size of the published ones.
const MAX_TZF_BYTES: u64 = 256 * 1024 * 1024;
const MAX_VAD_BYTES: u64 = 16 * 1024 * 1024;
const MAX_LID_BYTES: u64 = 32 * 1024 * 1024;

/// Runs a downloaded TinyASR pack on the CPU.
pub struct TinyAsrTranscriber {
    models: tinyasr::Models,
    lid: Option<lid::Model>,
    /// Codes of `models`; never empty.
    langs: Vec<String>,
}

impl TinyAsrTranscriber {
    pub fn load(store: &ModelStore, entry: &ModelEntry, threads: NonZeroU8) -> Result<Self> {
        if entry.kind() != ModelKind::Stt {
            return Err(CoreError::WrongModelKind);
        }
        let Engine::TinyAsr {
            model,
            vad,
            lid: lid_file,
        } = entry.engine()
        else {
            return Err(failed(format!("{} is not a TinyASR model", entry.id())));
        };
        if !store.is_installed(entry) {
            return Err(CoreError::ModelNotInstalled(entry.id().to_string()));
        }
        let dir = store.model_dir(entry.id());
        let threads = usize::from(threads.get());
        let vad_bytes = read_model_bytes(&dir.join(vad.as_str()), MAX_VAD_BYTES)?;
        let models = {
            let asr = read_model_bytes(&dir.join(model.as_str()), MAX_TZF_BYTES)?;
            guarded(|| {
                tinyasr::Models::load(tinyasr::Files {
                    asr: &asr,
                    vad: &vad_bytes,
                })
                .map(|mut models| {
                    models.set_threads(threads);
                    models
                })
            })?
            .map_err(|reason| failed(format!("{}: {reason}", model.as_str())))?
        };
        let lid = lid_file
            .as_ref()
            .map(|name| {
                let bytes = read_model_bytes(&dir.join(name.as_str()), MAX_LID_BYTES)?;
                guarded(|| {
                    let mut lid = lid::Model::from_bytes(&bytes)?;
                    lid.set_vad(&vad_bytes)?;
                    lid.set_threads(threads);
                    Ok(lid)
                })?
                .map_err(|reason: &str| failed(format!("{}: {reason}", name.as_str())))
            })
            .transpose()?;
        let langs = candidate_langs(entry.languages(), &models.langs());
        Ok(Self { models, lid, langs })
    }
}

impl Transcriber for TinyAsrTranscriber {
    fn transcribe(&self, samples_16k_mono: &[f32]) -> Result<String> {
        if samples_16k_mono.is_empty() {
            return Ok(String::new());
        }
        guarded(|| {
            let langs = choose_langs(self.lid.as_ref(), &self.langs, samples_16k_mono);
            let mut text = String::new();
            for word in tinyasr::Transcription::new(
                &self.models,
                samples_16k_mono,
                &langs,
                tinyasr::DEFAULT_BEAM,
            )
            .flatten()
            {
                push_word(&mut text, &word);
            }
            text.trim().to_owned()
        })
    }
}

fn failed(message: String) -> CoreError {
    CoreError::Transcription(message)
}

/// The library checks most of a model file, but a crafted one can still make it panic (an
/// import from Hugging Face may be anything). Models are read-only once loaded, so a panic can't
/// leave one half changed.
fn guarded<T>(body: impl FnOnce() -> T) -> Result<T> {
    catch_unwind(AssertUnwindSafe(body))
        .map_err(|_| failed("TinyASR stopped on a damaged model".into()))
}

/// A model file, unzipped if it is a `.gz`, that is at most `max_bytes` once unzipped.
fn read_model_bytes(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let damaged = || failed(format!("{name} is damaged"));
    let too_large = || failed(format!("{name} is too large (over {max_bytes} bytes)"));
    let file = File::open(path)?;
    let limit = max_bytes.saturating_add(1);
    let mut bytes = Vec::new();
    if name.ends_with(".gz") {
        let mut decoder = GzDecoder::new(BufReader::new(file));
        decoder
            .by_ref()
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(|_| damaged())?;
        // The decoder stops after the first gzip member and says nothing about what follows.
        // At the limit it hasn't reached that end yet; the size check below refuses the file.
        let complete = u64::try_from(bytes.len()).is_ok_and(|len| len <= max_bytes);
        if complete && !decoder.into_inner().fill_buf()?.is_empty() {
            return Err(damaged());
        }
    } else {
        if file.metadata()?.len() > max_bytes {
            return Err(too_large());
        }
        file.take(limit).read_to_end(&mut bytes)?;
    }
    if u64::try_from(bytes.len()).map_or(true, |len| len > max_bytes) {
        return Err(too_large());
    }
    Ok(bytes)
}

/// "hi" of "hi-Deva", "uz" of "uz_cyrillic".
fn base(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// The one of `codes` that is `wanted`, else the first in the same base language.
fn match_code<'a>(wanted: &str, codes: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    codes
        .clone()
        .find(|code| code.eq_ignore_ascii_case(wanted))
        .or_else(|| {
            codes
                .into_iter()
                .find(|code| base(code).eq_ignore_ascii_case(base(wanted)))
        })
}

/// The codes of the model for the entry's languages; all of the model's when there are none.
fn candidate_langs(wanted: &[String], known: &[&str]) -> Vec<String> {
    let mut langs: Vec<String> = Vec::new();
    for code in wanted
        .iter()
        .filter_map(|tag| match_code(tag, known.iter().copied()))
    {
        if !langs.iter().any(|lang| lang == code) {
            langs.push(code.to_owned());
        }
    }
    if langs.is_empty() {
        langs = known.iter().map(|code| (*code).to_owned()).collect();
    }
    langs
}

/// The language spoken in `samples`, or every candidate when that can't be told: the
/// recognizer then tries each, at that many times the cost.
fn choose_langs<'a>(
    lid: Option<&lid::Model>,
    candidates: &'a [String],
    samples: &[f32],
) -> Vec<&'a str> {
    let all: Vec<&str> = candidates.iter().map(String::as_str).collect();
    let (Some(lid), true) = (lid, all.len() > 1) else {
        return all;
    };
    // A word too short to count as speech there may still be one for the recognizer.
    let speech = lid.speech(samples).filter(|speech| !speech.is_empty());
    let probs = lid.predict_parallel(speech.as_deref().unwrap_or(samples), lid::Mode::Fast);
    let ranked = lid.top(&lid.restrict(&probs, &all), probs.len());
    match best_match(&ranked, candidates) {
        Some(lang) => vec![lang],
        None => all,
    }
}

/// The candidate for the likeliest language in `ranked` (best first) that is one.
fn best_match<'a>(ranked: &[(&str, f32)], candidates: &'a [String]) -> Option<&'a str> {
    ranked
        .iter()
        .filter(|(code, p)| *code != "other" && *p > 0.0)
        .find_map(|(code, _)| match_code(code, candidates.iter().map(String::as_str)))
}

fn push_word(out: &mut String, word: &tinyasr::Word) {
    if !word.join && !out.is_empty() && !out.ends_with('\n') {
        out.push(' ');
    }
    out.push_str(&word.text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    fn gz(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    /// The message of a refused file; it names the file, never its folder.
    fn refusal(path: &Path, limit: u64) -> String {
        match read_model_bytes(path, limit) {
            Err(CoreError::Transcription(message)) => message,
            other => panic!("not refused: {:?}", other.map(|bytes| bytes.len())),
        }
    }

    #[test]
    fn model_files_are_read_plain_or_unzipped_up_to_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("a.tzf");
        let zipped = dir.path().join("a.tzf.gz");
        std::fs::write(&plain, b"12345678").unwrap();
        std::fs::write(&zipped, gz(b"12345678")).unwrap();
        for path in [&plain, &zipped] {
            assert_eq!(read_model_bytes(path, 8).unwrap(), b"12345678");
            let message = refusal(path, 7);
            assert!(message.contains("too large"), "{message}");
            assert!(message.contains("a.tzf"), "{message}");
            assert!(!message.contains(dir.path().to_str().unwrap()), "{message}");
        }
    }

    #[test]
    fn a_gzip_bomb_stops_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.tzf.gz");
        let bomb = gz(&vec![0; 32 * 1024 * 1024]);
        assert!(bomb.len() < 64 * 1024);
        std::fs::write(&path, bomb).unwrap();
        assert!(refusal(&path, 1024).contains("too large"));
    }

    #[test]
    fn damaged_gzip_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin.gz");
        let good = gz(b"some model bytes, some model bytes");
        let mut bad_checksum = good.clone();
        let at = bad_checksum.len() - 8;
        bad_checksum[at] ^= 0xff;
        for bytes in [
            &b"not gzip at all"[..],
            &good[..good.len() / 2],
            &good[..good.len() - 4],
            &bad_checksum,
            &[],
        ] {
            std::fs::write(&path, bytes).unwrap();
            let message = refusal(&path, 1024);
            assert!(message.contains("damaged"), "{message}");
        }
        assert!(matches!(
            read_model_bytes(&dir.path().join("none.gz"), 1024),
            Err(CoreError::Io(_))
        ));
    }

    #[test]
    fn anything_after_the_first_gzip_member_is_damage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.tzf.gz");
        let good = gz(b"12345678");
        let mut damaged_second = good.clone();
        let at = damaged_second.len() - 8;
        damaged_second[at] ^= 0xff;
        for tail in [&b"garbage"[..], &[0], &damaged_second, &good[..5], &good] {
            std::fs::write(&path, [&good, tail].concat()).unwrap();
            let message = refusal(&path, 1024);
            assert!(message.contains("damaged"), "{message}");
        }
        // Past the first read of the buffer, too.
        let noise: Vec<u8> = (0..100_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let large = gz(&noise);
        std::fs::write(&path, &large).unwrap();
        assert_eq!(read_model_bytes(&path, 100_000).unwrap(), noise);
        std::fs::write(&path, [&large[..], b"x"].concat()).unwrap();
        assert!(refusal(&path, 100_000).contains("damaged"));
    }

    #[test]
    fn candidates_are_the_entrys_languages_the_model_knows() {
        let hindi = ["hi", "hi-Deva", "mr", "mr-Deva", "ur"];
        for (wanted, known, expected) in [
            // The exact code wins over the same language in another script or punctuation.
            (&["hi", "mr", "ur"][..], &hindi[..], &["hi", "mr", "ur"][..]),
            (&["hi-Deva"], &hindi, &["hi-Deva"]),
            (&["HI"], &hindi, &["hi"]),
            (&["hi", "xx"], &hindi, &["hi"]),
            (&["hi", "hi-IN"], &hindi, &["hi"]),
            // The base language when there is no exact match, either way round.
            (&["en-US"], &["es", "en"], &["en"]),
            (&["uz"], &["uz_cyrillic", "uz_latin"], &["uz_cyrillic"]),
            // Nothing usable: every language of the model.
            (&[], &["en", "es"], &["en", "es"]),
            (&["und"], &["en", "es"], &["en", "es"]),
            (&["ja"], &["en", "es"], &["en", "es"]),
        ] {
            assert_eq!(
                candidate_langs(&strings(wanted), known),
                expected,
                "{wanted:?} of {known:?}"
            );
        }
    }

    #[test]
    fn the_most_likely_usable_language_is_picked() {
        let candidates = strings(&["hi", "ur"]);
        let pick = |ranked: &[(&str, f32)]| best_match(ranked, &candidates).map(str::to_owned);
        assert_eq!(
            pick(&[("other", 0.6), ("ur", 0.3), ("hi", 0.1)]).as_deref(),
            Some("ur")
        );
        assert_eq!(
            pick(&[("en", 0.6), ("HI-latn", 0.4)]).as_deref(),
            Some("hi")
        );
        assert_eq!(pick(&[("other", 0.9), ("en", 0.1)]), None);
        assert_eq!(pick(&[("other", 1.0), ("ur", 0.0)]), None, "no evidence");
        assert_eq!(pick(&[("ur", f32::NAN)]), None);
    }

    #[test]
    fn words_are_spaced_except_joined_ones_and_after_a_line_break() {
        let word = |text: &str, join: bool| tinyasr::Word {
            text: text.into(),
            start: 0.0,
            end: 0.0,
            join,
        };
        let mut out = String::new();
        for next in [
            word("one", false),
            word("two", false),
            word("three", true),
            word("four\n", false),
            word("five", false),
        ] {
            push_word(&mut out, &next);
        }
        assert_eq!(out, "one twothree four\nfive");
    }

    /// A language model of `width` with no layers: "es" wins by its bias, whatever it hears.
    fn tiny_lid(width: u32) -> Vec<u8> {
        let mut bytes = b"TLID".to_vec();
        for value in [1, 1, width, 1, 0, 2] {
            bytes.extend(u32::to_le_bytes(value)); // version, mels, width, heads, layers, languages
        }
        bytes.extend(b"\x02en\x02es");
        bytes.extend(vec![0; 201 * 4]);
        let zeros = |rows: u32, columns: u32| (rows, columns, vec![0.0; (rows * columns) as usize]);
        for (rows, columns, values) in [
            zeros(width, 3), // conv1
            zeros(width, 1),
            zeros(width, width * 3), // conv2
            zeros(width, 1),
            zeros(width, 1), // output norm
            zeros(width, 1),
            zeros(1, width), // pooling
            zeros(1, 1),
            zeros(width, 1), // norm
            zeros(width, 1),
            zeros(2, width), // head
            (2, 1, vec![0.0, 5.0]),
        ] {
            bytes.push(0);
            bytes.extend(rows.to_le_bytes());
            bytes.extend(columns.to_le_bytes());
            for value in values {
                bytes.extend(f32::to_le_bytes(value));
            }
        }
        bytes
    }

    #[test]
    fn a_panic_inside_the_library_is_an_error() {
        // Width 0 passes its header check, then panics while loading or predicting.
        let candidates = strings(&["en", "es"]);
        let outcome = guarded(|| {
            let lid = lid::Model::from_bytes(&tiny_lid(0)).expect("the library accepts it");
            choose_langs(Some(&lid), &candidates, &[0.1; 16_000]).len()
        });
        assert!(matches!(outcome, Err(CoreError::Transcription(_))));
    }

    #[test]
    fn detection_narrows_several_candidates_to_one() {
        let lid = lid::Model::from_bytes(&tiny_lid(4)).unwrap();
        let samples = [0.1; 16_000];
        let choose = |lid, candidates: &[&str]| -> Vec<String> {
            let candidates = strings(candidates);
            strings(&choose_langs(lid, &candidates, &samples))
        };
        assert_eq!(choose(Some(&lid), &["en", "es", "it"]), ["es"]);
        assert_eq!(
            choose(Some(&lid), &["en", "it"]),
            ["en"],
            "es can't be used"
        );
        assert_eq!(choose(Some(&lid), &["en"]), ["en"], "nothing to choose");
        assert_eq!(
            choose(Some(&lid), &["ta", "te"]),
            ["ta", "te"],
            "unknown to it"
        );
        assert_eq!(choose(None, &["en", "es"]), ["en", "es"]);
    }

    fn entry(engine: serde_json::Value, names: &[&str]) -> ModelEntry {
        let files: Vec<_> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "url": format!("https://huggingface.co/o/m/resolve/0123456789012345678901234567890123456789/{name}"),
                    "sha256": "0".repeat(64),
                    "size_bytes": 4,
                })
            })
            .collect();
        let json = serde_json::json!({
            "id": "test-model", "tier": "lite", "languages": ["en"], "license": "MIT",
            "attribution": "test", "recommend_min_ram_bytes": null, "engine": engine, "files": files,
        });
        ModelEntry::parse(&json.to_string()).unwrap()
    }

    #[test]
    fn load_refuses_other_kinds_engines_missing_and_damaged_models() {
        let root = tempfile::tempdir().unwrap();
        let store = ModelStore::new(root.path());
        let load = |entry: &ModelEntry| {
            TinyAsrTranscriber::load(&store, entry, NonZeroU8::MIN)
                .err()
                .expect("refused")
        };
        let voice = entry(
            serde_json::json!({"type": "kokoro", "model": "m", "voices": "v", "tokens": "t", "lexicon": "l"}),
            &["m", "v", "t", "l"],
        );
        assert!(matches!(load(&voice), CoreError::WrongModelKind));

        let names = ["a.tzf.gz", "silero_vad.onnx", "tinylid.bin"];
        let tiny = entry(
            serde_json::json!({"type": "tiny-asr", "model": names[0], "vad": names[1], "lid": names[2]}),
            &names,
        );
        assert!(matches!(load(&tiny), CoreError::ModelNotInstalled(id) if id == "test-model"));

        let dir = store.model_dir(tiny.id());
        std::fs::create_dir_all(&dir).unwrap();
        for name in names.iter().chain(&["m", "t"]) {
            std::fs::write(dir.join(name), b"junk").unwrap();
        }
        assert!(
            matches!(load(&tiny), CoreError::Transcription(message) if message.contains("a.tzf.gz"))
        );
        let ctc = entry(
            serde_json::json!({"type": "nemo-ctc", "model": "m", "tokens": "t"}),
            &["m", "t"],
        );
        assert!(
            matches!(load(&ctc), CoreError::Transcription(message) if message.contains("TinyASR"))
        );
    }
}
