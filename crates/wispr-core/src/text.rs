/// The three pieces of a field after dictation. `prefix` and `suffix` are the
/// user's own text, unchanged; every space we add lives in `insert`.
/// No `Debug`: it would print what the user wrote.
#[derive(Clone, PartialEq, Eq)]
pub struct Joined {
    pub prefix: String,
    pub insert: String,
    pub suffix: String,
}

impl Joined {
    pub fn full(&self) -> String {
        [
            self.prefix.as_str(),
            self.insert.as_str(),
            self.suffix.as_str(),
        ]
        .concat()
    }
}

/// Fits a transcript between the text before and after the cursor: spacing,
/// first-letter case and a duplicate full stop.
pub fn join_parts(before: &str, transcript: &str, after: &str) -> Joined {
    let mut insert = transcript.split_whitespace().collect::<Vec<_>>().join(" ");

    if after.starts_with(is_punctuation) && insert.ends_with('.') && !insert.ends_with("...") {
        insert.pop();
    }
    if !starts_sentence(before) && !keeps_capital(&insert) {
        insert = lowercase_first(&insert);
    }

    if let (Some(first), Some(last)) = (insert.chars().next(), insert.chars().next_back()) {
        let leading = needs_leading_space(before, first);
        let trailing = needs_trailing_space(last, after);
        if leading {
            insert.insert(0, ' ');
        }
        if trailing {
            insert.push(' ');
        }
    }

    Joined {
        prefix: before.to_string(),
        insert,
        suffix: after.to_string(),
    }
}

fn needs_leading_space(before: &str, first: char) -> bool {
    let Some(left) = before.chars().next_back() else {
        return false;
    };
    !(left.is_whitespace()
        || is_punctuation(first)
        || is_opener(left)
        || ends_with_opening_straight_quote(before)
        || (is_cjk(left) && is_cjk(first)))
}

fn needs_trailing_space(last: char, after: &str) -> bool {
    let Some(right) = after.chars().next() else {
        return false;
    };
    !(right.is_whitespace()
        || is_punctuation(right)
        || is_closer(right)
        || starts_with_closing_straight_quote(after)
        || (is_cjk(last) && is_cjk(right)))
}

/// True at the start of the field, on a new line, or after `.`, `!` or `?`.
/// Quotes and brackets next to the cursor are looked through.
fn starts_sentence(before: &str) -> bool {
    before
        .chars()
        .rev()
        .find(|&c| {
            c == '\n'
                || !(c.is_whitespace() || is_opener(c) || is_closer(c) || is_straight_quote(c))
        })
        .is_none_or(|c| matches!(c, '\n' | '.' | '!' | '?'))
}

/// Words whose capital is part of the spelling: `I`, `I'm`, `NASA`, `iPhone`, `A.`
fn keeps_capital(text: &str) -> bool {
    let word = text.split_whitespace().next().unwrap_or_default();
    let mut rest = word.chars();
    let first = rest.next();
    let rest = rest.as_str();

    let is_pronoun_i = first == Some('I') && !rest.starts_with(char::is_alphanumeric);
    let is_initial = first.is_some_and(char::is_uppercase) && rest == ".";
    is_pronoun_i || is_initial || rest.contains(char::is_uppercase)
}

fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        // One capital can lower-case to several characters, so this is an iterator.
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn is_punctuation(c: char) -> bool {
    // `।` and `॥` are the danda and double danda that end sentences in Hindi and other Indic scripts.
    matches!(
        c,
        '.' | ',' | '!' | '?' | ';' | ':' | '،' | '؛' | '؟' | '।' | '॥'
    )
}

fn is_opener(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '“' | '‘' | '«' | '¿' | '¡')
}

fn is_closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '”' | '’' | '»')
}

fn is_straight_quote(c: char) -> bool {
    matches!(c, '"' | '\'')
}

/// A straight quote looks the same on both sides; whitespace outside it tells which it is.
fn ends_with_opening_straight_quote(before: &str) -> bool {
    let mut chars = before.chars().rev();
    chars.next().is_some_and(is_straight_quote)
        && chars
            .next()
            .is_none_or(|c| c.is_whitespace() || is_opener(c))
}

fn starts_with_closing_straight_quote(after: &str) -> bool {
    let mut chars = after.chars();
    chars.next().is_some_and(is_straight_quote)
        && chars
            .next()
            .is_none_or(|c| c.is_whitespace() || is_punctuation(c) || is_closer(c))
}

/// Han, Hiragana and Katakana are written without spaces between words.
fn is_cjk(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{30FF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
    )
}
