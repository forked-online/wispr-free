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
        let lexicon = Self::parse(&String::from_utf8_lossy(&bytes));
        if lexicon.words.is_empty() {
            return Err(CoreError::Synthesis("the lexicon has no words".into()));
        }
        Ok(lexicon)
    }

    /// Lines are `word p h o n e s` or `word || p h o n e s`; the last entry for a word counts.
    fn parse(text: &str) -> Self {
        let mut words = HashMap::new();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((word, phonemes)) = line
                .split_once("||")
                .or_else(|| line.trim_start().split_once(char::is_whitespace))
            else {
                continue;
            };
            let phonemes: String = phonemes.split_whitespace().collect();
            let word = word.trim().to_lowercase();
            if !word.is_empty() && !phonemes.is_empty() {
                words.insert(word.into(), phonemes.into());
            }
        }
        Self { words }
    }

    /// Unicode codepoints for `GenerationConfig::phoneme_codepoints`. Words the lexicon lacks are
    /// left out. Empty when no word is left.
    pub fn phonemes(&self, text: &str) -> Vec<i32> {
        let mut out = String::new();
        let mut word = String::new();
        let mut spoken = false;
        // The space at the end finishes the last word.
        for ch in text.chars().chain([' ']) {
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
                        _ if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
                        _ => {}
                    }
                }
            }
        }
        if !spoken {
            return Vec::new();
        }
        out.trim_end()
            .chars()
            .filter_map(|ch| i32::try_from(u32::from(ch)).ok())
            .collect()
    }

    /// False when nothing of `word` is known.
    fn push_word(&self, out: &mut String, word: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    const LEXICON: &str = "# comment\n\
        the ð ə\nTests t ˈ ɛ s t s\npass p ˈ æ s\ndon't d ˈ O n t\n'tis t ˈ ɪ z\n\
        two || t ˈ u\r\nthirds θ ˈ ɜ ɹ d z\nre-run ɹ i ɹ ˈ ʌ n\nmodel m ˈ ɑ d ᵊ l\n\
        empty\npass p ˈ æ ː s\n\n";

    fn speak(text: &str) -> String {
        KokoroLexicon::parse(LEXICON)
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
