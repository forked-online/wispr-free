//! Checks and text clean-up in front of Supertonic (#134).
//!
//! Supertonic has no phoneme input, and `sherpa-onnx` logs the sentence when something goes wrong
//! with it. So only characters the voice knows are passed on.

use crate::{CoreError, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The known indexers have 262,144 bytes: one entry for every character up to U+FFFF.
const MAX_INDEXER_BYTES: u64 = 4 * 1024 * 1024;

/// The characters a voice knows, from its `unicode_indexer.bin`: little-endian `i32` token numbers
/// by codepoint, negative for a character the voice does not know.
pub struct SupertonicIndexer {
    known: Vec<bool>,
    /// The library splits characters like `é` before it looks them up, so the indexer lacks them.
    parts: HashMap<char, String>,
}

impl SupertonicIndexer {
    pub fn load(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_INDEXER_BYTES + 1)
            .read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_INDEXER_BYTES) {
            return Err(CoreError::TooLarge {
                limit: MAX_INDEXER_BYTES,
            });
        }
        let (entries, rest) = bytes.as_chunks::<4>();
        if entries.is_empty() || !rest.is_empty() {
            return Err(CoreError::Synthesis(
                "the voice's character list has a wrong size".into(),
            ));
        }
        Ok(Self {
            known: entries
                .iter()
                .map(|entry| i32::from_le_bytes(*entry) >= 0)
                .collect(),
            parts: decompositions(),
        })
    }

    /// `text` with only characters the voice knows. Empty when there is nothing to read.
    ///
    /// Follows `SupertonicUnicodeProcessor::PreprocessText`, so that a character the library would
    /// replace is not lost here.
    pub fn speakable(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            // The library replaces this one before it splits characters.
            let ch = if ch == '´' { '\'' } else { ch };
            // An accent goes with its letter.
            let is_accent = |part: char| matches!(part, '\u{300}'..='\u{36f}');
            let mut push = |part: char| {
                if is_accent(part) && out.chars().last().is_none_or(char::is_whitespace) {
                    return;
                }
                match replacement(part) {
                    Some(new) => out.extend(new.chars().filter(|&ch| ch == ' ' || self.knows(ch))),
                    None if self.knows(part) => out.push(part),
                    None if is_accent(part) || is_invisible(part) => {}
                    // A gap, so that `5×3` is not read as 53.
                    None => out.push(' '),
                }
            };
            if let Some(jamo) = split_hangul(ch) {
                jamo.into_iter().flatten().for_each(&mut push);
            } else if let Some(parts) = self.parts.get(&ch) {
                parts.chars().for_each(&mut push);
            } else {
                push(ch);
            }
        }
        out.trim().to_owned()
    }

    fn knows(&self, ch: char) -> bool {
        // The library drops everything above U+FFFF, whatever the indexer says.
        u16::try_from(u32::from(ch))
            .is_ok_and(|code| self.known.get(usize::from(code)) == Some(&true))
    }
}

/// What the library replaces before the lookup.
fn replacement(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\u{2600}'..='\u{27bf}' | '©' | '\\' => "",
        '–' | '—' | '‐' | '‑' => "-",
        '“' | '”' => "\"",
        '‘' | '’' | '`' => "'",
        '_' | '[' | ']' | '|' | '/' | '#' | '→' | '←' => " ",
        '@' => " at ",
        _ if ch.is_whitespace() => " ",
        _ => return None,
    })
}

fn is_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
    )
}

/// A Korean syllable as its two or three letters.
fn split_hangul(ch: char) -> Option<[Option<char>; 3]> {
    let index = u32::from(ch).checked_sub(0xac00).filter(|i| *i < 11_172)?;
    let last = index % 28;
    Some([
        char::from_u32(0x1100 + index / 588),
        char::from_u32(0x1161 + index % 588 / 28),
        (last > 0).then(|| char::from_u32(0x11a7 + last)).flatten(),
    ])
}

fn decompositions() -> HashMap<char, String> {
    include_str!("../assets/nfkd.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut chars = line
                .split(' ')
                .filter_map(|hex| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32));
            Some((chars.next()?, chars.collect()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An indexer with 65,536 entries that knows only `known`.
    fn indexer(known: &str) -> SupertonicIndexer {
        let mut entries = vec![-1_i32; 0x1_0000];
        for (id, ch) in known.chars().enumerate() {
            entries[usize::try_from(u32::from(ch)).unwrap()] = i32::try_from(id).unwrap();
        }
        let bytes: Vec<u8> = entries.iter().flat_map(|id| id.to_le_bytes()).collect();
        SupertonicIndexer::parse(&bytes).unwrap()
    }

    /// Like the real one: ASCII without some symbols, and accents without accented letters.
    fn english() -> SupertonicIndexer {
        let ascii: String = (' '..='~')
            .filter(|ch| !"#=@[\\]^_`{|}".contains(*ch))
            .collect();
        indexer(&format!("{ascii}\u{301}\u{308}"))
    }

    #[test]
    fn refuses_an_indexer_of_a_wrong_size() {
        assert!(SupertonicIndexer::parse(&[]).is_err());
        assert!(SupertonicIndexer::parse(&[0; 3]).is_err());
        assert!(SupertonicIndexer::parse(&[0; 4097]).is_err());
        let limit = usize::try_from(MAX_INDEXER_BYTES).unwrap();
        assert!(SupertonicIndexer::parse(&vec![0; limit]).is_ok());
        assert!(matches!(
            SupertonicIndexer::parse(&vec![0; limit + 4]),
            Err(CoreError::TooLarge { .. })
        ));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unicode_indexer.bin");
        assert!(SupertonicIndexer::load(&path).is_err(), "no file");
        std::fs::write(&path, vec![0; limit + 4]).unwrap();
        assert!(matches!(
            SupertonicIndexer::load(&path),
            Err(CoreError::TooLarge { .. })
        ));
    }

    #[test]
    fn leaves_nothing_when_no_character_is_known() {
        let indexer = english();
        for text in [
            "",
            " \n",
            "🎉🎉",
            "தமிழ்",
            "🎉🎉 தமிழ்",
            "❤️",
            "й",
            "漢字",
            "= ={}",
        ] {
            assert_eq!(indexer.speakable(text), "", "{text:?}");
        }
        assert_eq!(indexer_without_characters().speakable("hi"), "");
    }

    fn indexer_without_characters() -> SupertonicIndexer {
        indexer("")
    }

    #[test]
    fn drops_only_what_the_voice_does_not_know() {
        let indexer = english();
        assert_eq!(indexer.speakable("Tests pass, 100%!"), "Tests pass, 100%!");
        assert_eq!(indexer.speakable("done 🎉").as_str(), "done");
        assert_eq!(
            indexer.speakable("re\u{ad}port 1\u{fe0f}\u{20e3}"),
            "report 1"
        );
        assert_eq!(indexer.speakable("5×3"), "5 3", "not fifty-three");
        assert_eq!(indexer.speakable("𝐀b"), "b", "beyond U+FFFF");
    }

    #[test]
    fn an_index_beyond_the_file_is_not_known() {
        let short = SupertonicIndexer::parse(&0_i32.to_le_bytes().repeat(0x62)).unwrap();
        assert_eq!(short.speakable("abc"), "a");
        // One entry for U+1D400, which the library drops before the lookup.
        let long = SupertonicIndexer::parse(&vec![0; 4 * 0x1_d401]).unwrap();
        assert_eq!(long.speakable("𝐀"), "");
    }

    #[test]
    fn keeps_what_the_library_splits_or_replaces() {
        let indexer = english();
        assert_eq!(indexer.speakable("café naïve"), "cafe\u{301} nai\u{308}ve");
        assert_eq!(
            indexer.speakable("Dvořák"),
            "Dvora\u{301}k",
            "an unknown accent goes"
        );
        assert_eq!(indexer.speakable("“don’t” – `x`…"), "\"don't\" - 'x'...");
        assert_eq!(indexer.speakable("a\u{a0}b\nc\td"), "a b c d");
        assert_eq!(
            indexer.speakable("me@home snake_case"),
            "me at home snake case"
        );
        assert_eq!(indexer.speakable("ﬁle ５ ´"), "file 5 '");
    }

    #[test]
    fn splits_korean_syllables() {
        let korean = indexer("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}\u{1109}");
        assert_eq!(
            korean.speakable("한글 사"),
            "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} \u{1109}\u{1161}"
        );
    }

    #[test]
    fn reads_the_whole_decomposition_table() {
        let parts = decompositions();
        assert_eq!(parts.len(), 3881);
        assert_eq!(parts[&'½'], "1\u{2044}2");
        assert!(parts.values().all(|parts| !parts.is_empty()));
    }
}
