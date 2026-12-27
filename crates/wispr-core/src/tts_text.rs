//! Offline text preparation for on-device TTS (#135).
//!
//! Turns markdown-heavy coding-agent replies into clean, speakable sentences and expands numbers
//! into English words so lexicon-only engines (such as Kokoro in sherpa-onnx >= 2.0) never drop
//! issue numbers, versions, or percentages.

/// Hard cap on input length before cleaning so huge logs never blow memory.
pub const MAX_TTS_INPUT_CHARS: usize = 50_000;
/// Target maximum length of one streaming sentence chunk.
pub const DEFAULT_SENTENCE_MAX_CHARS: usize = 240;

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

/// Splits cleaned text into streaming sentence chunks capped around `max_chars`.
pub fn split_sentences(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(20);
    let mut sentences = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            push_split(&mut sentences, &mut current, max_chars);
            i += 1;
            continue;
        }
        current.push(ch);
        let at_end = i + 1 == chars.len();
        let next_is_space = !at_end && chars[i + 1].is_whitespace();
        let is_boundary = matches!(ch, '!' | '?')
            || (ch == '.' && (at_end || next_is_space) && !is_decimal_dot(&chars, i));
        if is_boundary {
            push_split(&mut sentences, &mut current, max_chars);
        }
        i += 1;
    }
    push_split(&mut sentences, &mut current, max_chars);
    sentences
}

fn is_decimal_dot(chars: &[char], idx: usize) -> bool {
    idx > 0
        && idx + 1 < chars.len()
        && chars[idx - 1].is_ascii_digit()
        && chars[idx + 1].is_ascii_digit()
}

fn push_split(out: &mut Vec<String>, current: &mut String, max_chars: usize) {
    let trimmed = current.trim();
    if trimmed.is_empty() {
        current.clear();
        return;
    }
    if trimmed.chars().count() <= max_chars {
        out.push(trimmed.to_owned());
        current.clear();
        return;
    }
    for piece in break_long_sentence(trimmed, max_chars) {
        if !piece.is_empty() {
            out.push(piece);
        }
    }
    current.clear();
}

fn break_long_sentence(sentence: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = sentence.trim();
    while !rest.is_empty() {
        if rest.chars().count() <= max_chars {
            out.push(rest.to_owned());
            break;
        }
        let byte_limit = char_limit_byte_index(rest, max_chars);
        let prefix = &rest[..byte_limit];
        let cut = prefix
            .rfind([',', ';', ':'])
            .map(|idx| idx + 1)
            .filter(|idx| *idx >= byte_limit / 3)
            .or_else(|| prefix.rfind(char::is_whitespace))
            .unwrap_or(byte_limit);
        let (head, tail) = rest.split_at(cut);
        let head = head.trim();
        if !head.is_empty() {
            out.push(head.to_owned());
        }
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
        if trimmed.starts_with("```") {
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

fn strip_markdown_links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close_bracket) = s[i + 1..].find(']').map(|off| i + 1 + off) {
                if bytes.get(close_bracket + 1) == Some(&b'(') {
                    if let Some(close_paren) = s[close_bracket + 2..]
                        .find(')')
                        .map(|off| close_bracket + 2 + off)
                    {
                        out.push_str(&s[i + 1..close_bracket]);
                        i = close_paren + 1;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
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

    if let Some(expanded) = expand_numeric_token(core) {
        return format!("{lead}{expanded}{trail}");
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
    let slash_count = core.matches('/').count();
    if slash_count < 2 {
        return None;
    }
    let trimmed = core.trim_end_matches('/');
    let base = trimmed.rsplit('/').next()?;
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
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'#' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let start = i + 1;
            let mut end = start;
            while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
            if let Ok(n) = s[start..end].parse::<u64>() {
                out.push_str("number ");
                out.push_str(&number_to_words(n));
                i = end;
                continue;
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            if ch.is_ascii_digit() {
                let mut end = i;
                while bytes
                    .get(end)
                    .is_some_and(|b| b.is_ascii_digit() || *b == b'.' || *b == b'%')
                {
                    end += 1;
                }
                let slice = &s[i..end];
                if let Some(expanded) = expand_numeric_token(slice) {
                    out.push_str(&expanded);
                    i = end;
                    continue;
                }
            }
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn expand_numeric_token(core: &str) -> Option<String> {
    if let Some(rest) = core.strip_prefix('#') {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            let n = rest.parse::<u64>().ok()?;
            return Some(format!("number {}", number_to_words(n)));
        }
    }
    if let Some(rest) = core
        .strip_prefix('v')
        .or_else(|| core.strip_prefix('V'))
        .filter(|r| r.contains('.') && r.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    {
        let parts: Option<Vec<String>> = rest
            .split('.')
            .map(|seg| seg.parse::<u64>().ok().map(number_to_words))
            .collect();
        return parts.map(|p| format!("version {}", p.join(" point ")));
    }
    if let Some(rest) = core.strip_suffix('%') {
        if let Some(inner) = expand_plain_number_or_decimal(rest) {
            return Some(format!("{inner} percent"));
        }
    }
    expand_plain_number_or_decimal(core)
}

fn expand_plain_number_or_decimal(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        let n = s.parse::<u64>().ok()?;
        return Some(number_to_words(n));
    }
    if let Some((whole, frac)) = s.split_once('.') {
        if !whole.is_empty()
            && !frac.is_empty()
            && whole.bytes().all(|b| b.is_ascii_digit())
            && frac.bytes().all(|b| b.is_ascii_digit())
        {
            let w = whole.parse::<u64>().ok()?;
            let frac_words: Vec<&'static str> = frac.bytes().map(digit_word).collect();
            return Some(format!(
                "{} point {}",
                number_to_words(w),
                frac_words.join(" ")
            ));
        }
    }
    None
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
        return n
            .to_string()
            .bytes()
            .map(digit_word)
            .collect::<Vec<_>>()
            .join(" ");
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
