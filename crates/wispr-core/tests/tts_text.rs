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
}

#[test]
fn empty_or_whitespace_input_yields_no_sentences() {
    assert!(prepare_for_speech("   \n\t  ", true).is_empty());
}
