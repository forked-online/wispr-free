/// Computes word error rate after applying the benchmark's text normalization.
pub fn wer(reference: &str, hypothesis: &str) -> Option<f64> {
    let (errors, words) = word_errors(reference, hypothesis);
    (words > 0).then_some(errors as f64 / words as f64)
}

/// Returns the fewest word substitutions, deletions and insertions that turn the
/// hypothesis into the reference, and the number of reference words.
///
/// This is the Levenshtein table: cell (i, j) is the cost of matching the first
/// `i` reference words with the first `j` hypothesis words.
///
/// ```text
///            ""  the  cat
///       ""    0    1    2
///       the   1    0    1
///       hat   2    1    1   <- one substitution
/// ```
///
/// A cell only needs its left, upper and upper-left neighbours, so two rows are enough.
/// To score many clips together, add up the errors and the words, then divide once.
pub fn word_errors(reference: &str, hypothesis: &str) -> (usize, usize) {
    let reference = normalize(reference);
    let hypothesis = normalize(hypothesis);
    let mut previous: Vec<usize> = (0..=hypothesis.len()).collect();
    let mut current = vec![0; hypothesis.len() + 1];
    for (i, word) in reference.iter().enumerate() {
        current[0] = i + 1;
        for (j, candidate) in hypothesis.iter().enumerate() {
            current[j + 1] = if word == candidate {
                previous[j]
            } else {
                1 + previous[j].min(current[j]).min(previous[j + 1])
            };
        }
        std::mem::swap(&mut previous, &mut current);
    }
    (previous[hypothesis.len()], reference.len())
}

/// Splits text into comparable words: lower-case, no punctuation, and the few
/// titles our references spell out. Digits are left alone ("20" is not "twenty").
pub fn normalize(text: &str) -> Vec<String> {
    let lower = text.to_lowercase().replace('’', "'");
    let chars: Vec<char> = lower.chars().collect();
    let mut tokens = Vec::new();
    let mut token = String::new();
    for (index, ch) in chars.iter().copied().enumerate() {
        let internal_apostrophe = ch == '\''
            && !token.is_empty()
            && chars
                .get(index + 1)
                .is_some_and(|next| next.is_alphanumeric());
        if ch.is_alphanumeric() || internal_apostrophe {
            token.push(ch);
        } else if !token.is_empty() {
            tokens.push(std::mem::take(&mut token));
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
        .into_iter()
        .flat_map(|word| match word.as_str() {
            "mr" => vec!["mister".to_owned()],
            "mrs" => vec!["missus".to_owned()],
            "dr" => vec!["doctor".to_owned()],
            _ => vec![word],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_word_edits_and_normalizes_text() {
        assert_eq!(wer("one two three four", "one two three four"), Some(0.0));
        assert_eq!(wer("one two three four", "one two wrong four"), Some(0.25));
        assert_eq!(wer("one two", ""), Some(1.0));
        assert_eq!(wer("one", "one two three"), Some(2.0));
        assert_eq!(wer("Hello, World!", "hello world"), Some(0.0));
        assert_eq!(wer("", "anything"), None);
    }

    #[test]
    fn normalizes_punctuation_apostrophes_and_abbreviations() {
        assert_eq!(normalize("Hello,  WORLD!"), vec!["hello", "world"]);
        assert_eq!(normalize("don't stop—now"), vec!["don't", "stop", "now"]);
        assert_eq!(
            normalize("Mr. Mrs. Dr."),
            vec!["mister", "missus", "doctor"]
        );
        assert_eq!(normalize("20"), vec!["20"]);
    }
}
