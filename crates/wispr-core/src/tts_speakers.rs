//! What the speakers of a voice are called (#144): Kokoro's from its ONNX file, Supertonic's by number,
//! because its files name nobody.

use crate::manifest::{Engine, ModelEntry};
use crate::store::ModelStore;
use crate::{CoreError, Result};
use serde::Serialize;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

/// Six sizes and at most 64 MiB of numbers, the limit in `sherpa-onnx`.
const MAX_VOICE_BYTES: u64 = VOICE_HEADER_BYTES + 64 * 1024 * 1024;
const VOICE_HEADER_BYTES: u64 = 48;

/// One speaker of a voice, for the app's UI.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpeakerInfo {
    /// The number the engine knows it by.
    pub id: i32,
    /// "Heart", or "Voice 4" when the files don't say.
    pub name: String,
    /// Accent and voice type, as in "US F".
    pub detail: Option<String>,
    /// As in `ModelEntry::languages`.
    pub language: Option<String>,
}

/// More are not listed. Kokoro has 54, its Chinese edition 103.
const MAX_SPEAKERS: usize = 256;
/// Bytes of one speaker in Kokoro's `voices.bin`: 510 styles of 256 `f32`.
const KOKORO_SPEAKER_BYTES: u64 = 510 * 256 * 4;
const MAX_NAME_CHARS: usize = 32;

/// `ModelProto.metadata_props` in onnx.proto.
const METADATA_FIELD: u64 = 14;
const MAX_METADATA_BYTES: u64 = 64 * 1024;
/// A real file has a few dozen fields at its top level.
const MAX_FIELDS: usize = 10_000;

/// The speakers of an installed voice, in the engine's order. Reads a few KB of its files, however
/// large they are. A Kokoro voice with unreadable names still lists numbered speakers.
pub fn tts_model_speakers(store: &ModelStore, entry: &ModelEntry) -> Result<Vec<SpeakerInfo>> {
    if !store.is_installed(entry) {
        return Err(CoreError::ModelNotInstalled(entry.id().to_string()));
    }
    let dir = store.model_dir(entry.id());
    match entry.engine() {
        Engine::Kokoro { model, voices, .. } => Ok(kokoro_speakers(
            &dir.join(model.as_str()),
            &dir.join(voices.as_str()),
        )),
        Engine::Supertonic { voice_style, .. } => {
            let count = check_voice(&dir.join(voice_style.as_str()))?;
            Ok(ids(usize::try_from(count).unwrap_or(MAX_SPEAKERS))
                .map(|id| SpeakerInfo {
                    language: Some("en".to_owned()),
                    ..numbered(id)
                })
                .collect())
        }
        Engine::NemoTransducer { .. }
        | Engine::MoonshineV2 { .. }
        | Engine::NemoCtc { .. }
        | Engine::OmnilingualCtc { .. }
        | Engine::Whisper { .. }
        | Engine::TinyAsr { .. } => Err(CoreError::WrongModelKind),
    }
}

fn ids(count: usize) -> impl Iterator<Item = i32> {
    (0..).take(count.min(MAX_SPEAKERS))
}

fn numbered(id: i32) -> SpeakerInfo {
    SpeakerInfo {
        id,
        name: format!("Voice {}", id.saturating_add(1)),
        detail: None,
        language: None,
    }
}

/// `sherpa-onnx` takes the number of speakers from the model file, so that one counts.
fn kokoro_speakers(model: &Path, voices: &Path) -> Vec<SpeakerInfo> {
    let metadata = onnx_metadata(model);
    let names: Vec<&str> = metadata
        .names
        .as_deref()
        .map(|names| names.split(',').map(str::trim).collect())
        .unwrap_or_default();
    let count = metadata
        .count
        .or_else(|| {
            let len = std::fs::metadata(voices).ok()?.len();
            let count = usize::try_from(len / KOKORO_SPEAKER_BYTES).ok()?;
            (count > 0 && len % KOKORO_SPEAKER_BYTES == 0).then_some(count)
        })
        .unwrap_or(names.len());
    ids(count)
        .zip(names.into_iter().chain(std::iter::repeat("")))
        .map(|(id, raw)| kokoro_speaker(id, raw))
        .collect()
}

/// `af_heart` is "Heart", a US English female voice. Any other pattern only gets its number: an
/// imported file can say anything.
fn kokoro_speaker(id: i32, raw: &str) -> SpeakerInfo {
    let Some((prefix, name)) = raw.split_once('_') else {
        return numbered(id);
    };
    let plain = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    let words: Vec<String> = name
        .split('_')
        .filter_map(|word| {
            let first = word.chars().next()?.to_ascii_uppercase();
            Some(format!("{first}{}", word.get(1..)?))
        })
        .collect();
    match kokoro_accent(prefix) {
        Some((detail, language))
            if !words.is_empty() && name.len() <= MAX_NAME_CHARS && name.chars().all(plain) =>
        {
            SpeakerInfo {
                id,
                name: words.join(" "),
                detail: Some(detail.to_owned()),
                language: Some(language.to_owned()),
            }
        }
        _ => numbered(id),
    }
}

fn kokoro_accent(prefix: &str) -> Option<(&'static str, &'static str)> {
    Some(match prefix {
        "af" => ("US F", "en"),
        "am" => ("US M", "en"),
        "bf" => ("UK F", "en"),
        "bm" => ("UK M", "en"),
        "ef" => ("ES F", "es"),
        "em" => ("ES M", "es"),
        "ff" => ("FR F", "fr"),
        "fm" => ("FR M", "fr"),
        "hf" => ("HI F", "hi"),
        "hm" => ("HI M", "hi"),
        "if" => ("IT F", "it"),
        "im" => ("IT M", "it"),
        "jf" => ("JA F", "ja"),
        "jm" => ("JA M", "ja"),
        "pf" => ("PT F", "pt"),
        "pm" => ("PT M", "pt"),
        "zf" => ("ZH F", "zh"),
        "zm" => ("ZH M", "zh"),
        _ => return None,
    })
}

#[derive(Default)]
struct OnnxMetadata {
    count: Option<usize>,
    names: Option<String>,
}

/// What can be read before the file ends or stops making sense; the rest stays empty.
fn onnx_metadata(path: &Path) -> OnnxMetadata {
    let mut found = OnnxMetadata::default();
    if let Ok(file) = File::open(path) {
        let _ended = read_metadata(&mut BufReader::new(file), &mut found);
    }
    found
}

/// Walks the top-level protobuf fields and jumps over all but the metadata, so also over the
/// weights. `None` at the end of the file and at anything that is not valid.
fn read_metadata(file: &mut BufReader<File>, found: &mut OnnxMetadata) -> Option<()> {
    let len = file.get_ref().metadata().ok()?.len();
    for _ in 0..MAX_FIELDS {
        let key = read_varint(file)?;
        let skip = match key & 7 {
            0 => {
                read_varint(file)?;
                0
            }
            1 => 8,
            5 => 4,
            2 => {
                let size = read_varint(file)?;
                if size > len.checked_sub(file.stream_position().ok()?)? {
                    return None;
                }
                if key >> 3 == METADATA_FIELD && size <= MAX_METADATA_BYTES {
                    let mut entry = vec![0; usize::try_from(size).ok()?];
                    file.read_exact(&mut entry).ok()?;
                    note_property(&entry, found);
                    0
                } else {
                    size
                }
            }
            _ => return None,
        };
        file.seek_relative(i64::try_from(skip).ok()?).ok()?;
    }
    None
}

/// One `StringStringEntryProto`: the key is field 1, the value field 2.
fn note_property(mut entry: &[u8], found: &mut OnnxMetadata) -> Option<()> {
    let (mut key, mut value) = (None, None);
    while !entry.is_empty() {
        let field = read_varint(&mut entry)?;
        let size = usize::try_from(read_varint(&mut entry)?).ok()?;
        let (text, rest) = entry.split_at_checked(size)?;
        entry = rest;
        match field {
            0x0a => key = Some(text),
            0x12 => value = std::str::from_utf8(text).ok(),
            _ => return None,
        }
    }
    match key? {
        b"n_speakers" => found.count = value?.trim().parse().ok().filter(|count| *count > 0),
        b"speaker_names" => found.names = Some(value?.to_owned()),
        _ => {}
    }
    Some(())
}

fn read_varint(source: &mut impl Read) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let mut byte = [0];
        source.read_exact(&mut byte).ok()?;
        let bits = u64::from(byte[0] & 0x7f);
        // The tenth byte has room for one bit.
        if shift == 63 && bits > 1 {
            return None;
        }
        value |= bits << shift;
        if byte[0] < 0x80 {
            return Some(value);
        }
    }
    None
}

/// Refuses a `voice.bin` for which `sherpa-onnx` would end the process: six little-endian `i64`
/// sizes, then exactly as many `f32` as they say, for the same number of speakers in both halves.
/// Returns that number.
pub(crate) fn check_voice(path: &Path) -> Result<u64> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len > MAX_VOICE_BYTES {
        return Err(CoreError::TooLarge {
            limit: MAX_VOICE_BYTES,
        });
    }
    let mut header = Vec::new();
    file.by_ref()
        .take(VOICE_HEADER_BYTES)
        .read_to_end(&mut header)?;
    voice_size(&header)
        .filter(|(_, size)| *size == len)
        .map(|(speakers, _)| speakers)
        .ok_or_else(|| CoreError::Synthesis("the voice file is damaged".into()))
}

/// The speakers in a voice file with this header, and the size it must have.
fn voice_size(header: &[u8]) -> Option<(u64, u64)> {
    let (sizes, _) = header.as_chunks::<8>();
    let sizes: Vec<u64> = sizes
        .iter()
        .map(|size| u64::try_from(i64::from_le_bytes(*size)).ok())
        .collect::<Option<_>>()?;
    let [a, b, c, d, e, f] = sizes[..] else {
        return None;
    };
    if sizes.contains(&0) || a != d {
        return None;
    }
    let first = a.checked_mul(b)?.checked_mul(c)?;
    let second = d.checked_mul(e)?.checked_mul(f)?;
    let size = first
        .checked_add(second)?
        .checked_mul(4)?
        .checked_add(VOICE_HEADER_BYTES)?;
    Some((a, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::ModelManifest;
    use std::path::PathBuf;

    fn varint(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while value >= 0x80 {
            out.push(value as u8 | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
        out
    }

    fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
        [&varint(number << 3 | 2), &varint(bytes.len() as u64), bytes].concat()
    }

    fn property(key: &str, value: &str) -> Vec<u8> {
        field(
            14,
            &[field(1, key.as_bytes()), field(2, value.as_bytes())].concat(),
        )
    }

    /// Like a real one: the version, a producer, the weights, an opset, then the metadata.
    fn onnx(properties: &[(&str, &str)]) -> Vec<u8> {
        let mut out = [varint(1 << 3), varint(7)].concat();
        out.extend(field(2, b"onnx.quantize"));
        // Looks like metadata, but is inside the weights.
        out.extend(field(
            7,
            &[property("speaker_names", "am_wrong"), vec![0xff; 100_000]].concat(),
        ));
        out.extend(field(8, &[varint(2 << 3), varint(17)].concat()));
        for (key, value) in properties {
            out.extend(property(key, value));
        }
        out
    }

    fn voice_bin(speakers: i64) -> Vec<u8> {
        let mut out: Vec<u8> = [speakers, 1, 2, speakers, 1, 1]
            .iter()
            .flat_map(|size| size.to_le_bytes())
            .collect();
        out.extend(vec![0; usize::try_from(speakers).unwrap() * 12]);
        out
    }

    /// Installs a voice whose model or voice file is `special` and lists its speakers.
    fn speakers(engine: &str, special: &[u8]) -> Result<Vec<SpeakerInfo>> {
        speakers_with(engine, special, b"1234")
    }

    fn speakers_with(engine: &str, special: &[u8], voices: &[u8]) -> Result<Vec<SpeakerInfo>> {
        let root = tempfile::tempdir().unwrap();
        let engine = match engine {
            "kokoro" => serde_json::json!({"type": "kokoro", "model": "special.bin",
                "voices": "voices.bin", "tokens": "other.bin", "lexicon": "other.bin"}),
            "supertonic" => {
                serde_json::json!({"type": "supertonic", "duration_predictor": "other.bin",
                "text_encoder": "other.bin", "vector_estimator": "other.bin", "vocoder": "other.bin",
                "tts_json": "other.bin", "unicode_indexer": "voices.bin", "voice_style": "special.bin"})
            }
            _ => serde_json::json!({"type": "whisper", "encoder": "special.bin",
                "decoder": "voices.bin", "tokens": "other.bin"}),
        };
        let files = [
            ("special.bin", special),
            ("voices.bin", voices),
            ("other.bin", b"1234"),
        ];
        let listed: Vec<_> = files
            .iter()
            .map(|(name, bytes)| {
                serde_json::json!({"name": name, "size_bytes": bytes.len(),
                "url": format!("https://huggingface.co/a/b/resolve/{}/{name}", "0123456789".repeat(4)),
                "sha256": "0123456789abcdef".repeat(4)})
            })
            .collect();
        let manifest = ModelManifest::parse(
            &serde_json::json!({"version": 1, "models": [
                {"id": "stt", "tier": "lite", "languages": ["en"], "license": "MIT", "attribution": "t",
                 "recommend_min_ram_bytes": 0,
                 "engine": {"type": "nemo-ctc", "model": "other.bin", "tokens": "other.bin"},
                 "files": [listed[2]]},
                {"id": "voice", "tier": "lite", "languages": ["en"], "license": "MIT",
                 "attribution": "t", "recommend_min_ram_bytes": null, "engine": engine, "files": listed}
            ]})
            .to_string(),
        )
        .unwrap();
        let store = ModelStore::new(root.path());
        let entry = &manifest.models()[1];
        assert!(matches!(
            tts_model_speakers(&store, entry),
            Err(CoreError::ModelNotInstalled(_))
        ));
        let dir = store.model_dir(entry.id());
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in files {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        tts_model_speakers(&store, entry)
    }

    fn speaker(id: i32, name: &str, detail: &str, language: &str) -> SpeakerInfo {
        let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        SpeakerInfo {
            id,
            name: name.into(),
            detail: known(detail),
            language: known(language),
        }
    }

    #[test]
    fn kokoro_speakers_get_their_names_from_the_model_file() {
        let file = onnx(&[
            ("n_speakers", "6"),
            (
                "speaker_names",
                "af_heart,bf_emma,em_santa,nobody,am_,zm_yun_xi",
            ),
        ]);
        assert_eq!(
            speakers("kokoro", &file).unwrap(),
            [
                speaker(0, "Heart", "US F", "en"),
                speaker(1, "Emma", "UK F", "en"),
                speaker(2, "Santa", "ES M", "es"),
                speaker(3, "Voice 4", "", ""),
                speaker(4, "Voice 5", "", ""),
                speaker(5, "Yun Xi", "ZH M", "zh"),
            ]
        );
    }

    #[test]
    fn every_kokoro_prefix_has_its_accent_and_language() {
        for (prefix, detail, language) in [
            ("af", "US F", "en"),
            ("am", "US M", "en"),
            ("bf", "UK F", "en"),
            ("bm", "UK M", "en"),
            ("ef", "ES F", "es"),
            ("em", "ES M", "es"),
            ("ff", "FR F", "fr"),
            ("fm", "FR M", "fr"),
            ("hf", "HI F", "hi"),
            ("hm", "HI M", "hi"),
            ("if", "IT F", "it"),
            ("im", "IT M", "it"),
            ("jf", "JA F", "ja"),
            ("jm", "JA M", "ja"),
            ("pf", "PT F", "pt"),
            ("pm", "PT M", "pt"),
            ("zf", "ZH F", "zh"),
            ("zm", "ZH M", "zh"),
        ] {
            assert_eq!(
                kokoro_speaker(7, &format!("{prefix}_name")),
                speaker(7, "Name", detail, language)
            );
        }
        for odd in [
            "",
            "_",
            "af",
            "xf_a",
            "ax_a",
            "aff_a",
            "af__",
            "af_a\u{202e}b",
            "af_a b",
            "é_a",
            "af_é",
            &format!("af_{}", "a".repeat(33)),
        ] {
            assert_eq!(
                kokoro_speaker(0, odd),
                speaker(0, "Voice 1", "", ""),
                "{odd:?}"
            );
        }
    }

    #[test]
    fn kokoro_lists_as_many_speakers_as_the_engine_has() {
        let names = |properties: &[(&str, &str)]| -> Vec<String> {
            speakers("kokoro", &onnx(properties))
                .unwrap()
                .into_iter()
                .map(|speaker| speaker.name)
                .collect()
        };
        assert_eq!(
            names(&[("speaker_names", "af_sky,am_adam"), ("n_speakers", "3")]),
            ["Sky", "Adam", "Voice 3"]
        );
        assert_eq!(
            names(&[("speaker_names", "af_sky,am_adam"), ("n_speakers", "1")]),
            ["Sky"]
        );
        assert_eq!(names(&[("n_speakers", "2")]), ["Voice 1", "Voice 2"]);
        assert_eq!(names(&[("speaker_names", "af_sky")]), ["Sky"]);
        for count in ["0", "-1", "x", "", "99999999999999999999"] {
            assert!(names(&[("n_speakers", count)]).is_empty(), "{count:?}");
        }
        assert_eq!(names(&[("n_speakers", "2000000000")]).len(), MAX_SPEAKERS);
    }

    #[test]
    fn kokoro_without_metadata_counts_the_styles_in_its_voice_file() {
        let two = vec![0; 2 * 510 * 256 * 4];
        assert_eq!(
            speakers_with("kokoro", &onnx(&[]), &two).unwrap(),
            [speaker(0, "Voice 1", "", ""), speaker(1, "Voice 2", "", ""),]
        );
        assert!(speakers_with("kokoro", &onnx(&[]), &two[1..])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_damaged_or_hostile_model_file_gives_no_names_and_no_crash() {
        let good = onnx(&[("n_speakers", "1"), ("speaker_names", "af_sky")]);
        let huge = "af_sky,".repeat(20_000);
        let cases: [(&str, Vec<u8>); 9] = [
            ("text", b"not an onnx file".to_vec()),
            ("cut in the weights", good[..50_000].to_vec()),
            (
                "a length beyond the file",
                [varint(7 << 3 | 2), varint(u64::MAX >> 1)].concat(),
            ),
            (
                "a length beyond u64",
                [varint(14 << 3 | 2), vec![0xff; 11]].concat(),
            ),
            ("metadata cut short", {
                let mut file = good[..good.len() - 30].to_vec();
                file.extend([varint(14 << 3 | 2), varint(5000)].concat());
                file
            }),
            (
                "an inner length beyond its entry",
                field(14, &[varint(1 << 3 | 2), varint(1 << 40)].concat()),
            ),
            (
                "not UTF-8",
                field(14, &[field(1, b"n_speakers"), field(2, &[0xff])].concat()),
            ),
            ("oversized names", onnx(&[("speaker_names", &huge)])),
            (
                "endless small fields",
                [varint(1 << 3), varint(0)].concat().repeat(50_000),
            ),
        ];
        for (what, file) in cases {
            assert_eq!(speakers("kokoro", &file).unwrap(), [], "{what}");
        }
        // The names are optional: what was read before the damage still counts.
        assert_eq!(
            speakers("kokoro", &[&good[..], b"\xff\xff"].concat()).unwrap(),
            [speaker(0, "Sky", "US F", "en")]
        );
    }

    #[test]
    fn supertonic_speakers_are_only_numbered() {
        assert_eq!(
            speakers("supertonic", &voice_bin(2)).unwrap(),
            [
                speaker(0, "Voice 1", "", "en"),
                speaker(1, "Voice 2", "", "en")
            ]
        );
        assert_eq!(
            speakers("supertonic", &voice_bin(5000)).unwrap().len(),
            MAX_SPEAKERS
        );
        assert!(speakers("supertonic", b"damaged").is_err());
        let mut short = voice_bin(2);
        short.pop();
        assert!(speakers("supertonic", &short).is_err());
    }

    #[test]
    fn a_speech_model_has_no_speakers() {
        assert!(matches!(
            speakers("whisper", b"1234"),
            Err(CoreError::WrongModelKind)
        ));
    }

    #[test]
    fn the_ui_gets_every_key() {
        assert_eq!(
            serde_json::to_value(speaker(3, "Voice 4", "", "")).unwrap(),
            serde_json::json!({"id": 3, "name": "Voice 4", "detail": null, "language": null})
        );
    }

    fn spike(file: &str) -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
            .join(".cache/wispr-free/tts-spike")
            .join(file)
    }

    #[test]
    #[ignore = "needs the real voices in ~/.cache/wispr-free/tts-spike"]
    fn the_real_voices_have_their_speakers() {
        let kokoro = kokoro_speakers(
            &spike("kokoro/model.int8.onnx"),
            &spike("kokoro/voices.bin"),
        );
        assert_eq!(kokoro.len(), 54);
        assert_eq!(kokoro[3], speaker(3, "Heart", "US F", "en"));
        assert_eq!(kokoro[53], speaker(53, "Santa", "ES M", "es"));
        let english = |s: &&SpeakerInfo| s.language.as_deref() == Some("en");
        assert_eq!(kokoro.iter().filter(english).count(), 28);
        assert!(kokoro.iter().all(|speaker| speaker.detail.is_some()));
        assert_eq!(check_voice(&spike("supertonic/voice.bin")).unwrap(), 10);
    }

    #[test]
    fn a_voice_must_be_exactly_as_long_as_its_header_says() {
        let header = |sizes: [i64; 6]| -> Vec<u8> {
            sizes.iter().flat_map(|size| size.to_le_bytes()).collect()
        };
        assert_eq!(
            voice_size(&header([10, 50, 256, 10, 8, 16])),
            Some((10, 517_168)),
            "the real voice"
        );
        for sizes in [
            [0, 1, 1, 0, 1, 1],
            [1, -1, 1, 1, 1, 1],
            [1, 1, 1, 2, 1, 1],
            [i64::MAX, 2, 2, i64::MAX, 1, 1],
            [i64::MAX / 4, 1, 1, i64::MAX / 4, 4, 1],
        ] {
            assert_eq!(voice_size(&header(sizes)), None, "{sizes:?}");
        }
        assert_eq!(voice_size(&[1; 47]), None);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voice.bin");
        let mut voice = header([1, 1, 2, 1, 1, 1]);
        voice.extend([0; 12]);
        std::fs::write(&path, &voice).unwrap();
        assert!(check_voice(&path).is_ok());
        voice.push(0);
        std::fs::write(&path, &voice).unwrap();
        assert!(check_voice(&path).is_err());
    }
}
