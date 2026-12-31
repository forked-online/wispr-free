//! Offline text preparation for on-device TTS (#135).
//!
//! Turns markdown-heavy coding-agent replies into clean, speakable sentences and expands numbers
//! into English words so lexicon-only engines (such as Kokoro in sherpa-onnx >= 2.0) never drop
//! issue numbers, versions, or percentages.

/// Hard cap on input length before cleaning so huge logs never blow memory.
pub const MAX_TTS_INPUT_CHARS: usize = 50_000;
/// Target maximum length of one streaming sentence chunk.
pub const DEFAULT_SENTENCE_MAX_CHARS: usize = 240;

/// Fragments shorter than this ("Yes.", "Done.") are not worth their own synthesis call.
const TINY_FRAGMENT_CHARS: usize = 12;
const TRUNCATION_NOTE: &str = "Text truncated.";

/// Cleans `raw` into speakable prose and splits it into streaming sentence chunks.
pub fn prepare_for_speech(raw: &str, clean_markdown: bool) -> Vec<String> {
    let cleaned = clean_for_speech(raw, clean_markdown);
    if cleaned.is_empty() {
        return Vec::new();
    }
    split_sentences(&cleaned, DEFAULT_SENTENCE_MAX_CHARS)
}

/// Cleans `raw` for speech synthesis. When `clean_markdown` is false, markdown syntax is preserved
/// while numeric expressions are still expanded into words.
pub fn clean_for_speech(raw: &str, clean_markdown: bool) -> String {
    let (bounded, truncated) = cap_input(raw, MAX_TTS_INPUT_CHARS);
    let body = if clean_markdown {
        clean_markdown_text(bounded)
    } else {
        expand_numbers_and_collapse(bounded)
    };
    let body = body.trim();
    if body.is_empty() {
        return String::new();
    }
    if truncated {
        if ends_sentence(body) {
            format!("{body} {TRUNCATION_NOTE}")
        } else {
            format!("{body}. {TRUNCATION_NOTE}")
        }
    } else {
        body.to_owned()
    }
}

/// Splits cleaned text into streaming sentence chunks of at most `max_chars` (20 or more).
/// Chunks with nothing to speak are dropped, and tiny ones join a neighbour when both fit.
pub fn split_sentences(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(20);
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        let mut end = idx + ch.len_utf8();
        let mut is_boundary = ch == '\n';
        if is_sentence_end(ch) {
            // A run such as "?!" or "..." ends one sentence, not several.
            let mut only_dots = ch == '.';
            while let Some((next_idx, next)) = chars.next_if(|(_, c)| is_sentence_end(*c)) {
                only_dots &= next == '.';
                end = next_idx + next.len_utf8();
            }
            // A dot inside a word ("sherpa.rs", "0.04") does not end a sentence.
            is_boundary = !only_dots || chars.peek().is_none_or(|(_, c)| c.is_whitespace());
        }
        if is_boundary {
            push_split(&mut sentences, &text[start..end], max_chars);
            start = end;
        }
    }
    push_split(&mut sentences, &text[start..], max_chars);
    sentences
}

fn is_sentence_end(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?')
}

fn push_split(out: &mut Vec<String>, sentence: &str, max_chars: usize) {
    for piece in break_long_sentence(sentence, max_chars) {
        if !piece.contains(char::is_alphanumeric) {
            continue;
        }
        let piece_chars = piece.chars().count();
        if let Some(last) = out.last_mut() {
            let last_chars = last.chars().count();
            if last_chars.min(piece_chars) < TINY_FRAGMENT_CHARS
                && last_chars + 1 + piece_chars <= max_chars
            {
                last.push(' ');
                last.push_str(piece);
                continue;
            }
        }
        out.push(piece.to_owned());
    }
}

fn break_long_sentence(sentence: &str, max_chars: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = sentence.trim();
    while !rest.is_empty() {
        let byte_limit = char_limit_byte_index(rest, max_chars);
        if byte_limit == rest.len() {
            out.push(rest);
            break;
        }
        let prefix = &rest[..byte_limit];
        let cut = prefix
            .rfind([',', ';', ':'])
            .map(|idx| idx + 1)
            .filter(|idx| *idx >= byte_limit / 3)
            .or_else(|| prefix.rfind(char::is_whitespace))
            .unwrap_or(byte_limit);
        let (head, tail) = rest.split_at(cut);
        out.push(head.trim());
        rest = tail.trim_start();
    }
    out
}

fn char_limit_byte_index(s: &str, max_chars: usize) -> usize {
    s.char_indices()
        .nth(max_chars)
        .map_or(s.len(), |(idx, _)| idx)
}

fn cap_input(raw: &str, max_chars: usize) -> (&str, bool) {
    if raw.chars().count() <= max_chars {
        return (raw, false);
    }
    let limit = char_limit_byte_index(raw, max_chars);
    let prefix = &raw[..limit];
    let cut = prefix
        .rfind(['.', '!', '?', '\n'])
        .map(|idx| idx + 1)
        .filter(|idx| *idx >= limit / 2)
        .or_else(|| prefix.rfind(char::is_whitespace))
        .unwrap_or(limit);
    (&raw[..cut], true)
}

fn ends_sentence(s: &str) -> bool {
    s.chars()
        .last()
        .is_some_and(|ch| matches!(ch, '.' | '!' | '?' | ':' | ';'))
}

fn clean_markdown_text(input: &str) -> String {
    let mut segments: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut fence_lines = 0usize;
    let mut single_fence_line = String::new();

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if is_fence_line(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_lines = 0;
                single_fence_line.clear();
            } else {
                in_fence = false;
                if fence_lines > 1 {
                    segments.push("Code block skipped.".to_owned());
                } else if fence_lines == 1 {
                    let cleaned = clean_inline_fragment(&single_fence_line);
                    if !cleaned.is_empty() {
                        segments.push(cleaned);
                    }
                }
            }
            continue;
        }
        if in_fence {
            if !trimmed.is_empty() {
                fence_lines += 1;
                if fence_lines == 1 {
                    single_fence_line = trimmed.to_owned();
                }
            }
            continue;
        }
        if trimmed.is_empty() || is_horizontal_rule(trimmed) || is_table_separator(trimmed) {
            continue;
        }

        let (line_text, add_period_if_bare) = strip_block_prefix(trimmed);
        let cleaned = clean_inline_fragment(line_text);
        if cleaned.is_empty() {
            continue;
        }
        if add_period_if_bare && !ends_sentence(&cleaned) {
            segments.push(format!("{cleaned}."));
        } else {
            segments.push(cleaned);
        }
    }
    if in_fence && fence_lines > 0 {
        segments.push("Code block skipped.".to_owned());
    }

    collapse_spaces(&segments.join(" "))
}

/// "```" or "```rust". With more backticks after the opening ones ("```foo```") it is an inline
/// code span on one line, as in CommonMark.
fn is_fence_line(line: &str) -> bool {
    line.starts_with("```") && !line.trim_start_matches('`').contains('`')
}

fn is_horizontal_rule(line: &str) -> bool {
    let chars: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    chars.len() >= 3
        && (chars.iter().all(|c| *c == '-')
            || chars.iter().all(|c| *c == '*')
            || chars.iter().all(|c| *c == '_'))
}

fn is_table_separator(line: &str) -> bool {
    line.contains('|')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// Strips headings, blockquotes, and list markers. Returns `(rest, should_terminate_with_period)`.
fn strip_block_prefix(line: &str) -> (&str, bool) {
    let mut s = line.trim_start();
    let mut structural = false;

    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    if s.starts_with('#') {
        let stripped = s.trim_start_matches('#');
        if stripped.starts_with(char::is_whitespace) {
            s = stripped.trim_start();
            structural = true;
        }
    }
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
        .or_else(|| s.strip_prefix("• "))
    {
        s = rest.trim_start();
        structural = true;
    } else if let Some(rest) = strip_ordered_list_prefix(s) {
        s = rest;
        structural = true;
    }
    if s.starts_with('|') && s.ends_with('|') && s.len() > 2 {
        s = s.trim_matches('|').trim();
        structural = true;
    }
    (s, structural)
}

fn strip_ordered_list_prefix(s: &str) -> Option<&str> {
    let digits_end = s.find(|c: char| !c.is_ascii_digit())?;
    if digits_end == 0 {
        return None;
    }
    let after = &s[digits_end..];
    let after = after
        .strip_prefix(". ")
        .or_else(|| after.strip_prefix(") "))?;
    Some(after.trim_start())
}

fn clean_inline_fragment(line: &str) -> String {
    let no_links = strip_markdown_links(line);
    let no_emphasis = strip_inline_markers(&no_links);
    let mut words = Vec::new();
    for raw_token in no_emphasis.split_whitespace() {
        let transformed = transform_token(raw_token);
        if !transformed.is_empty() {
            words.push(transformed);
        }
    }
    collapse_spaces(&words.join(" "))
}

/// `[label](url)` becomes `label`. Reads the line once: a bracket never searches again for a `]`
/// already found, and stops looking when the rest of the line can hold no link.
fn strip_markdown_links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut from = 0;
    let mut close_bracket = 0;
    while let Some(open) = s[from..].find('[').map(|off| from + off) {
        from = open + 1;
        if close_bracket < from {
            let Some(off) = s[from..].find(']') else {
                break;
            };
            close_bracket = from + off;
        }
        if !s[close_bracket + 1..].starts_with('(') {
            continue;
        }
        let url = close_bracket + 2;
        let Some(close_paren) = s[url..].find(')').map(|off| url + off) else {
            break;
        };
        out.push_str(&s[copied..open]);
        out.push_str(&s[from..close_bracket]);
        copied = close_paren + 1;
        from = copied;
    }
    out.push_str(&s[copied..]);
    out
}

fn strip_inline_markers(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '`' | '*' | '~' => {}
            '|' => out.push_str(", "),
            _ => out.push(ch),
        }
    }
    out
}

fn transform_token(token: &str) -> String {
    let (lead, core, trail) = split_wrapping_punct(token);
    if core.is_empty() {
        return token.to_owned();
    }

    if let Some(host) = extract_url_host(core) {
        return format!("{lead}link to {host}{trail}");
    }

    if let Some(base) = extract_deep_path_basename(core) {
        return format!("{lead}{base}{trail}");
    }

    if let Some(version) = expand_version(core) {
        return format!("{lead}{version}{trail}");
    }

    let split_ident = split_identifier(core);
    let expanded = expand_numbers_in_text(&split_ident);
    format!("{lead}{expanded}{trail}")
}

fn split_wrapping_punct(token: &str) -> (&str, &str, &str) {
    let start = token
        .find(|c: char| !matches!(c, '(' | '[' | '"' | '\''))
        .unwrap_or(token.len());
    let rest = &token[start..];
    let end = rest
        .rfind(|c: char| {
            !matches!(
                c,
                '.' | ',' | ':' | ';' | '!' | '?' | ')' | ']' | '"' | '\''
            )
        })
        .map_or(0, |idx| {
            idx + rest[idx..].chars().next().map_or(0, char::len_utf8)
        });
    (&token[..start], &rest[..end], &rest[end..])
}

fn extract_url_host(core: &str) -> Option<&str> {
    let rest = core
        .strip_prefix("https://")
        .or_else(|| core.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.split('@').next_back()?;
    let host = host.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

fn extract_deep_path_basename(core: &str) -> Option<&str> {
    if core.starts_with("http://") || core.starts_with("https://") {
        return None;
    }
    let separators = ['/', '\\'];
    if core.matches(separators).count() < 2 {
        return None;
    }
    let base = core
        .trim_end_matches(separators)
        .rsplit(separators)
        .next()?;
    if base.is_empty() {
        None
    } else {
        Some(base)
    }
}

fn split_identifier(core: &str) -> String {
    if core.contains('_') {
        let parts: Vec<String> = core
            .split('_')
            .filter(|part| !part.is_empty())
            .map(split_camel_case)
            .collect();
        if !parts.is_empty() {
            return parts.join(" ");
        }
    }
    split_camel_case(core)
}

fn split_camel_case(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 2 {
        return word.to_owned();
    }
    let mut out = String::with_capacity(word.len() + 4);
    for (idx, &ch) in chars.iter().enumerate() {
        if idx > 0 {
            let prev = chars[idx - 1];
            let next = chars.get(idx + 1).copied();
            let lower_to_upper = prev.is_ascii_lowercase() && ch.is_ascii_uppercase();
            let acronym_to_word = prev.is_ascii_uppercase()
                && ch.is_ascii_uppercase()
                && next.is_some_and(|n| n.is_ascii_lowercase());
            if lower_to_upper || acronym_to_word {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out
}

fn expand_numbers_and_collapse(raw: &str) -> String {
    let mut out = Vec::new();
    for token in raw.split_whitespace() {
        out.push(expand_numbers_in_text(token));
    }
    collapse_spaces(&out.join(" "))
}

fn expand_numbers_in_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(ch) = rest.chars().next() {
        let after_hash = rest.strip_prefix('#').unwrap_or_default();
        let issue_len = digits_len(after_hash);
        let run_len = number_run_len(rest);
        if issue_len > 0 {
            out.push_str("number ");
            out.push_str(&digits_to_words(&after_hash[..issue_len]));
            rest = &after_hash[issue_len..];
        } else if run_len > 0 {
            out.push_str(&number_run_to_words(&rest[..run_len]));
            rest = &rest[run_len..];
            if let Some(tail) = rest.strip_prefix('%') {
                out.push_str(" percent");
                rest = tail;
            }
        } else {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

/// Byte length of the ASCII digits `s` starts with.
fn digits_len(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// Byte length of the number `s` starts with: digit groups joined by single dots. A dot with no
/// digit after it is sentence punctuation, not part of the number.
fn number_run_len(s: &str) -> usize {
    let mut len = digits_len(s);
    while len > 0 && s[len..].starts_with('.') {
        let group = digits_len(&s[len + 1..]);
        if group == 0 {
            break;
        }
        len += 1 + group;
    }
    len
}

/// Words for a run measured by `number_run_len`: an integer, a decimal, or dotted groups.
fn number_run_to_words(run: &str) -> String {
    match run.split_once('.') {
        Some((whole, frac)) if !frac.contains('.') => {
            format!("{} point {}", digits_to_words(whole), spell_digits(frac))
        }
        _ => dotted_groups_to_words(run),
    }
}

fn dotted_groups_to_words(run: &str) -> String {
    let groups: Vec<String> = run.split('.').map(digits_to_words).collect();
    groups.join(" point ")
}

/// "v0.1.0" becomes "version zero point one point zero".
fn expand_version(core: &str) -> Option<String> {
    let rest = core.strip_prefix(['v', 'V'])?;
    if !rest.contains('.') || number_run_len(rest) != rest.len() {
        return None;
    }
    Some(format!("version {}", dotted_groups_to_words(rest)))
}

/// Digits too long for `u64` are read one by one.
fn digits_to_words(digits: &str) -> String {
    digits
        .parse::<u64>()
        .map_or_else(|_| spell_digits(digits), number_to_words)
}

fn spell_digits(digits: &str) -> String {
    digits.bytes().map(digit_word).collect::<Vec<_>>().join(" ")
}

fn digit_word(b: u8) -> &'static str {
    match b {
        b'0' => "zero",
        b'1' => "one",
        b'2' => "two",
        b'3' => "three",
        b'4' => "four",
        b'5' => "five",
        b'6' => "six",
        b'7' => "seven",
        b'8' => "eight",
        b'9' => "nine",
        _ => "",
    }
}

fn number_to_words(n: u64) -> String {
    if n == 0 {
        return "zero".to_owned();
    }
    if n >= 1_000_000_000 {
        return spell_digits(&n.to_string());
    }
    let mut parts = Vec::new();
    let millions = n / 1_000_000;
    let thousands = (n / 1_000) % 1_000;
    let remainder = n % 1_000;
    if millions > 0 {
        parts.push(format!("{} million", under_thousand(millions)));
    }
    if thousands > 0 {
        parts.push(format!("{} thousand", under_thousand(thousands)));
    }
    if remainder > 0 {
        parts.push(under_thousand(remainder));
    }
    parts.join(" ")
}

fn under_thousand(n: u64) -> String {
    const ONES: [&str; 20] = [
        "",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    let mut parts = Vec::new();
    let hundreds = (n / 100) as usize;
    let rem = (n % 100) as usize;
    if hundreds > 0 {
        parts.push(format!("{} hundred", ONES[hundreds]));
    }
    if rem >= 20 {
        let ten = rem / 10;
        let one = rem % 10;
        if one > 0 {
            parts.push(format!("{} {}", TENS[ten], ONES[one]));
        } else {
            parts.push(TENS[ten].to_owned());
        }
    } else if rem > 0 {
        parts.push(ONES[rem].to_owned());
    }
    parts.join(" ")
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmatched_brackets_take_linear_time() {
        // Each input makes a naive scan read the rest of the line again at every bracket, which
        // takes minutes at this length; one pass takes milliseconds.
        let count = 2_000_000;
        let started = std::time::Instant::now();
        for input in [
            "[".repeat(count),
            format!("{}]", "[".repeat(count)),
            "[a](".repeat(count),
        ] {
            assert!(strip_markdown_links(&input) == input);
        }
        let elapsed = started.elapsed();
        assert!(elapsed.as_secs() < 10, "took {elapsed:?}");
    }
}
