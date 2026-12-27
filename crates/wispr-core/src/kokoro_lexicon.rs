//! Turns text into Kokoro's phonemes with the voice's lexicon file (#137).
//!
//! `sherpa-onnx` can do this too, but it logs every word the lexicon lacks, which on a phone puts
//! parts of what is read into logcat. So the lookup happens here and the library gets phonemes only.

use crate::{CoreError, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The largest known lexicon has 6 MB.
const MAX_LEXICON_BYTES: u64 = 64 * 1024 * 1024;

// A voice can come from anyone, so a short sentence must not grow into gigabytes of phonemes.

/// The largest known lexicon has 178,401 words.
const MAX_LEXICON_ENTRIES: usize = 500_000;

/// The longest known pronunciation has 51 phonemes. Entries over the limit are skipped.
const MAX_PRONUNCIATION_CHARS: usize = 128;

/// What is left of a longer sentence is not spoken.
const MAX_SENTENCE_CODEPOINTS: usize = 2_048;

pub struct KokoroLexicon {
    /// Lowercase word to its phonemes, one character each.
    words: HashMap<Box<str>, Box<str>>,
}

impl KokoroLexicon {
    pub fn load(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_LEXICON_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_LEXICON_BYTES) {
            return Err(CoreError::TooLarge {
                limit: MAX_LEXICON_BYTES,
            });
        }
        let lexicon = Self::parse(&String::from_utf8_lossy(&bytes))?;
        if lexicon.words.is_empty() {
            return Err(CoreError::Synthesis("the lexicon has no words".into()));
        }
        Ok(lexicon)
    }

    /// Lines are `word p h o n e s` or `word || p h o n e s`; the last entry for a word counts.
    fn parse(text: &str) -> Result<Self> {
        let mut words: HashMap<Box<str>, Box<str>> = HashMap::new();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((word, phonemes)) = line
                .split_once("||")
                .or_else(|| line.trim_start().split_once(char::is_whitespace))
            else {
                continue;
            };
            let phonemes = phonemes.chars().filter(|ch| !ch.is_whitespace());
            // Counted first, so an oversized entry is never copied.
            let count = phonemes.clone().take(MAX_PRONUNCIATION_CHARS + 1).count();
            let word = word.trim().to_lowercase();
            if word.is_empty() || count == 0 || count > MAX_PRONUNCIATION_CHARS {
                continue;
            }
            if words.len() == MAX_LEXICON_ENTRIES && !words.contains_key(word.as_str()) {
                return Err(CoreError::Synthesis(
                    "the lexicon has too many words".into(),
                ));
            }
            words.insert(word.into(), phonemes.collect::<String>().into());
        }
        Ok(Self { words })
    }

    /// Unicode codepoints for `GenerationConfig::phoneme_codepoints`. Words the lexicon lacks are
    /// left out. Empty when no word is left; at most `MAX_SENTENCE_CODEPOINTS`.
    pub fn phonemes(&self, text: &str) -> Vec<i32> {
        let mut out = Phonemes::default();
        let mut word = String::new();
        let mut spoken = false;
        // The space at the end finishes the last word.
        for ch in text.chars().chain([' ']) {
            if out.is_full() {
                break;
            }
            match ch {
                '’' | '‘' => word.push('\''),
                '‐' | '‑' => word.push('-'),
                '\'' | '-' => word.push(ch),
                _ if ch.is_alphanumeric() => word.push(ch),
                _ => {
                    spoken |= self.push_word(&mut out, &word);
                    word.clear();
                    match ch {
                        ',' | '.' | '!' | '?' | ';' | '—' | '…' => out.push(ch),
                        ':' => out.push(','), // as sherpa-onnx does
                        // Quotes, brackets and symbols only separate words.
                        _ if out.0.last().is_some_and(|last| *last != SPACE) => out.push(' '),
                        _ => {}
                    }
                }
            }
        }
        if !spoken {
            return Vec::new();
        }
        if out.0.last() == Some(&SPACE) {
            out.0.pop();
        }
        out.0
    }

    /// False when nothing of `word` is known.
    fn push_word(&self, out: &mut Phonemes, word: &str) -> bool {
        let word = word.to_lowercase();
        if let Some(phonemes) = self.find(&word) {
            out.push_str(phonemes);
            return true;
        }
        let mut found = false;
        for phonemes in word.split('-').filter_map(|part| self.find(part)) {
            out.push_str(phonemes);
            found = true;
        }
        found
    }

    /// `word` as it is, without quotes around it, or without its possessive ending.
    fn find(&self, word: &str) -> Option<&str> {
        let bare = word.trim_matches('\'');
        [word, bare, bare.strip_suffix("'s").unwrap_or(bare)]
            .into_iter()
            .find_map(|key| self.words.get(key))
            .map(AsRef::as_ref)
    }
}

const SPACE: i32 = 0x20;

/// Codepoints that never grow past `MAX_SENTENCE_CODEPOINTS`.
#[derive(Default)]
struct Phonemes(Vec<i32>);

impl Phonemes {
    fn is_full(&self) -> bool {
        self.0.len() >= MAX_SENTENCE_CODEPOINTS
    }

    fn push(&mut self, ch: char) {
        if !self.is_full() {
            self.0.extend(i32::try_from(u32::from(ch)));
        }
    }

    fn push_str(&mut self, phonemes: &str) {
        phonemes.chars().for_each(|ch| self.push(ch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEXICON: &str = "# comment\n\
        the ð ə\nTests t ˈ ɛ s t s\npass p ˈ æ s\ndon't d ˈ O n t\n'tis t ˈ ɪ z\n\
        two || t ˈ u\r\nthirds θ ˈ ɜ ɹ d z\nre-run ɹ i ɹ ˈ ʌ n\nmodel m ˈ ɑ d ᵊ l\n\
        empty\npass p ˈ æ ː s\n\n";

    fn speak(text: &str) -> String {
        KokoroLexicon::parse(LEXICON)
            .unwrap()
            .phonemes(text)
            .into_iter()
            .map(|code| char::from_u32(u32::try_from(code).unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn known_words_become_phonemes_with_their_punctuation() {
        assert_eq!(speak("The tests pass."), "ðə tˈɛsts pˈæːs.");
        assert_eq!(speak("TESTS: pass, the!"), "tˈɛsts, pˈæːs, ðə!");
    }

    #[test]
    fn unknown_words_leave_no_trace() {
        assert_eq!(speak("The XyzzySecretToken tests"), "ðə tˈɛsts");
        assert_eq!(speak("the-xyzzy tests"), "ðə tˈɛsts");
        assert_eq!(speak("XyzzySecretToken"), "");
        assert_eq!(speak("Xyzzy, secret! -- '' 😀 नमस्ते"), "");
        assert_eq!(speak(""), "");
        assert_eq!(speak("empty"), "", "an entry without phonemes is no entry");
    }

    #[test]
    fn quotes_brackets_and_symbols_never_cost_a_word() {
        for text in [
            "“tests” (pass)",
            "'tests' [pass]",
            "\"tests\"/pass",
            "‘tests’ *pass*",
        ] {
            assert_eq!(speak(text), "tˈɛsts pˈæːs", "{text}");
        }
    }

    #[test]
    fn apostrophes_and_hyphens_belong_to_the_word_first() {
        assert_eq!(speak("don't"), "dˈOnt");
        assert_eq!(speak("Don’t"), "dˈOnt");
        assert_eq!(speak("'tis"), "tˈɪz");
        assert_eq!(speak("re-run"), "ɹiɹˈʌn");
        assert_eq!(speak("two-thirds"), "tˈuθˈɜɹdz");
        assert_eq!(speak("the model's tests"), "ðə mˈɑdᵊl tˈɛsts");
    }

    #[test]
    fn an_oversized_pronunciation_is_skipped() {
        let longest = "a ".repeat(MAX_PRONUNCIATION_CHARS);
        let lexicon = KokoroLexicon::parse(&format!(
            "a {longest}\nb {longest}a\nb x\nc y\nc {longest}a"
        ))
        .unwrap();
        assert_eq!(lexicon.phonemes("a").len(), MAX_PRONUNCIATION_CHARS);
        assert_eq!(lexicon.phonemes("b"), [i32::from(b'x')]);
        assert_eq!(lexicon.phonemes("c"), [i32::from(b'y')]);
    }

    #[test]
    fn a_lexicon_with_too_many_words_is_an_error() {
        let mut text: String = (0..MAX_LEXICON_ENTRIES)
            .map(|n| format!("w{n} a\n"))
            .collect();
        text.push_str("w0 b\n");
        let lexicon = KokoroLexicon::parse(&text).unwrap();
        assert_eq!(lexicon.words.len(), MAX_LEXICON_ENTRIES);
        assert_eq!(lexicon.phonemes("w0"), [i32::from(b'b')]);
        text.push_str("onemore a\n");
        assert!(KokoroLexicon::parse(&text).is_err());
    }

    #[test]
    fn a_sentence_never_exceeds_the_codepoint_cap() {
        let lexicon =
            KokoroLexicon::parse(&format!("a {}", "b ".repeat(MAX_PRONUNCIATION_CHARS))).unwrap();
        for text in [
            "a ".repeat(1_000),
            "a-".repeat(1_000),
            format!("a{}", ".".repeat(5_000)),
        ] {
            let phonemes = lexicon.phonemes(&text);
            // One less when the cap falls on a space, which is trimmed.
            assert!(
                (MAX_SENTENCE_CODEPOINTS - 1..=MAX_SENTENCE_CODEPOINTS).contains(&phonemes.len()),
                "{}",
                phonemes.len()
            );
        }
    }

    /// Needs the voice: `WISPR_KOKORO_DIR=… cargo test … -- --ignored`.
    #[test]
    #[ignore = "needs WISPR_KOKORO_DIR"]
    fn the_real_lexicon_fits_the_caps() {
        let dir = std::env::var("WISPR_KOKORO_DIR").unwrap();
        let path = Path::new(&dir).join("lexicon-us-en.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        let words: std::collections::HashSet<_> = text
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .map(str::to_lowercase)
            .collect();
        let lexicon = KokoroLexicon::load(&path).unwrap();
        assert!(lexicon.words.len() > 100_000);
        for word in words {
            assert!(
                lexicon.words.contains_key(word.as_str()),
                "{word} was dropped"
            );
        }
    }

    #[test]
    fn a_missing_or_empty_lexicon_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexicon.txt");
        assert!(KokoroLexicon::load(&path).is_err());
        std::fs::write(&path, "# nothing\n").unwrap();
        assert!(KokoroLexicon::load(&path).is_err());
        std::fs::write(&path, LEXICON).unwrap();
        assert!(!KokoroLexicon::load(&path)
            .unwrap()
            .phonemes("the")
            .is_empty());
    }
}
