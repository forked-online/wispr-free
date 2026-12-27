use serde::Deserialize;
use wispr_core::tts_text::{
    clean_for_speech, prepare_for_speech, split_sentences, DEFAULT_SENTENCE_MAX_CHARS,
    MAX_TTS_INPUT_CHARS,
};

#[derive(Deserialize)]
struct Fixture {
    name: String,
    clean_markdown: bool,
    input: String,
    expected: String,
}

#[test]
fn cleans_agent_text_fixtures() {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("fixtures/tts_text.json")).expect("valid fixtures");
    for fixture in fixtures {
        let actual = clean_for_speech(&fixture.input, fixture.clean_markdown);
        assert_eq!(actual, fixture.expected, "fixture: {}", fixture.name);
    }
}

#[test]
fn truncates_oversized_input_at_max_chars() {
    let huge = "Hello world. ".repeat(5_000);
    assert!(huge.chars().count() > MAX_TTS_INPUT_CHARS);
    let cleaned = clean_for_speech(&huge, true);
    assert!(
        cleaned.ends_with("Text truncated."),
        "cleaned tail: {}",
        &cleaned[cleaned.len().saturating_sub(40)..]
    );
    assert!(cleaned.chars().count() <= MAX_TTS_INPUT_CHARS + 32);
}

#[test]
fn splits_sentences_into_streaming_chunks() {
    let text = "First sentence here. Second sentence is also concise! Third one asks a question? And a final clause.";
    let parts = split_sentences(text, DEFAULT_SENTENCE_MAX_CHARS);
    assert_eq!(
        parts,
        vec![
            "First sentence here.",
            "Second sentence is also concise!",
            "Third one asks a question?",
            "And a final clause."
        ]
    );
}

#[test]
fn breaks_long_sentences_without_losing_words() {
    let long = "alpha beta gamma delta, ".repeat(20);
    let parts = split_sentences(&long, 80);
    assert!(parts.len() > 2);
    assert!(parts.iter().all(|p| p.chars().count() <= 80));
    assert_eq!(parts.join(" "), long.trim());
}

#[test]
fn coalesces_repeated_sentence_punctuation() {
    assert_eq!(
        split_sentences(
            "Is that really true?! Then we should ship it... Tell everyone now!!!",
            DEFAULT_SENTENCE_MAX_CHARS
        ),
        vec![
            "Is that really true?!",
            "Then we should ship it...",
            "Tell everyone now!!!"
        ]
    );
}

#[test]
fn punctuation_only_input_yields_no_chunks() {
    for text in ["!".repeat(50_000), "! ? . ".repeat(1_000), "...".into()] {
        assert!(split_sentences(&text, DEFAULT_SENTENCE_MAX_CHARS).is_empty());
        assert!(prepare_for_speech(&text, true).is_empty());
        assert!(prepare_for_speech(&text, false).is_empty());
    }
    // The word before a punctuation flood is still spoken, once.
    let flood = format!("Hello{}", "!".repeat(1_000));
    assert_eq!(split_sentences(&flood, 40).len(), 1);
}

#[test]
fn merges_tiny_fragments_only_while_they_fit() {
    assert_eq!(
        split_sentences("Yes. The build passed on Linux. Done.", 240),
        vec!["Yes. The build passed on Linux. Done."]
    );
    let text = "Yes. ".repeat(100);
    let parts = split_sentences(&text, 40);
    assert!(parts.iter().all(|p| p.chars().count() <= 40), "{parts:?}");
    assert_eq!(parts.len(), 13);
    assert_eq!(parts.join(" "), text.trim());
}

#[test]
fn long_digit_runs_are_spoken_digit_by_digit_in_linear_time() {
    let digits = "7".repeat(50_000);
    for (input, clean) in [
        (digits.clone(), true),
        (digits.clone(), false),
        (format!("#{}", &digits[1..]), true),
        (format!("v1.{}", &digits[3..]), true),
        ("1.".repeat(25_000), true),
    ] {
        let start = std::time::Instant::now();
        let spoken = clean_for_speech(&input, clean);
        // Generous for a slow debug build; rescanning the run per digit takes far longer.
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert!(!spoken.contains(|c: char| c.is_ascii_digit()));
        assert!(!split_sentences(&spoken, DEFAULT_SENTENCE_MAX_CHARS).is_empty());
    }
    assert_eq!(
        clean_for_speech(&digits, true),
        vec!["seven"; 50_000].join(" ")
    );
}

#[test]
fn numbers_keep_trailing_sentence_punctuation() {
    for (input, expected) in [
        ("85%.", "eighty five percent."),
        ("85.", "eighty five."),
        ("0.04.", "zero point zero four."),
        ("#131.", "number one hundred thirty one."),
        ("Hit 85%. Good", "Hit eighty five percent. Good"),
        (
            "192.168.1.10",
            "one hundred ninety two point one hundred sixty eight point one point ten",
        ),
    ] {
        assert_eq!(clean_for_speech(input, false), expected, "raw: {input}");
        assert_eq!(clean_for_speech(input, true), expected, "clean: {input}");
    }
}

#[test]
fn same_line_triple_backticks_do_not_swallow_following_prose() {
    assert_eq!(
        clean_for_speech("```cargo test```\nAll green.\nShip it.", true),
        "cargo test All green. Ship it."
    );
    assert_eq!(
        clean_for_speech("```cargo test``` is green.\nShip it.", true),
        "cargo test is green. Ship it."
    );
    // A real fence after it still works, and an inline span inside a fence does not close it.
    assert_eq!(
        clean_for_speech("```a```\n```md\nx\n```b```\ny\n```\nDone.", true),
        "a Code block skipped. Done."
    );
}

#[test]
fn shortens_windows_and_mixed_deep_paths() {
    for (input, expected) in [
        (
            r"Edited C:\Users\dev\project\sherpa.rs.",
            "Edited sherpa.rs.",
        ),
        (r"Edited `C:\Users\dev\project\`", "Edited project"),
        (r"Edited C:\repo/crates/sherpa.rs", "Edited sherpa.rs"),
    ] {
        assert_eq!(clean_for_speech(input, true), expected);
    }
}

#[test]
fn empty_or_whitespace_input_yields_no_sentences() {
    assert!(prepare_for_speech("   \n\t  ", true).is_empty());
}

#[test]
fn fifty_thousand_unmatched_brackets_are_kept_as_they_are() {
    // The time limit is tested next to `strip_markdown_links`, where the input isn't capped.
    let unclosed = "[".repeat(50_000);
    assert_eq!(clean_for_speech(&unclosed, true), unclosed);
    let far_close = format!("{}]", "[".repeat(49_999));
    assert_eq!(clean_for_speech(&far_close, true), far_close);
}

#[test]
fn links_after_unmatched_brackets_still_become_their_label() {
    for (input, expected) in [
        ("[[ [docs](https://a.b/c) end", "[ [docs end"),
        ("[x] then [docs](https://a.b/c)", "[x] then docs"),
        ("[docs](https://a.b/c) then [open", "docs then [open"),
        ("[a](b [c](d", "[a](b [c](d"),
    ] {
        assert_eq!(clean_for_speech(input, true), expected, "{input}");
    }
}
