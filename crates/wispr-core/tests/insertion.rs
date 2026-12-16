use serde::Deserialize;
use wispr_core::insertion::{decide, verify, Caps, Decision, FallbackReason, FieldSnapshot};

#[derive(Deserialize)]
struct Fixture {
    name: String,
    start: Field,
    /// Missing means the field did not change while the user was speaking.
    now: Option<Field>,
    transcript: String,
    input_connection: bool,
    expect: Expect,
}

#[derive(Deserialize)]
struct Field {
    text: String,
    selection: (i32, i32),
    #[serde(default)]
    hint: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Expect {
    Commit { commit: String },
    Set { set: String, cursor_utf16: u32 },
    Fallback { fallback: String },
}

impl Field {
    fn snapshot(&self) -> FieldSnapshot {
        FieldSnapshot {
            text: self.text.clone(),
            sel_start: self.selection.0,
            sel_end: self.selection.1,
            showing_hint: self.hint,
        }
    }
}

const WITH_IC: Caps = Caps {
    has_input_connection: true,
};
const WITHOUT_IC: Caps = Caps {
    has_input_connection: false,
};

fn snapshot(text: &str, start: i32, end: i32) -> FieldSnapshot {
    FieldSnapshot {
        text: text.to_string(),
        sel_start: start,
        sel_end: end,
        showing_hint: false,
    }
}

#[test]
fn decides_according_to_shared_fixtures() {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!("fixtures/insertion.json"))
        .expect("insertion fixtures should be valid JSON");

    let mut failures = Vec::new();
    for fixture in &fixtures {
        let start = fixture.start.snapshot();
        let now = fixture.now.as_ref().unwrap_or(&fixture.start).snapshot();
        let caps = Caps {
            has_input_connection: fixture.input_connection,
        };
        let got = match decide(&start, Some(&now), &fixture.transcript, caps) {
            Decision::CommitText { text } => format!("commit {text:?}"),
            Decision::SetText { full, cursor_utf16 } => format!("set {full:?} at {cursor_utf16}"),
            Decision::Fallback { reason, transcript } => {
                assert_eq!(transcript, fixture.transcript, "{}", fixture.name);
                format!("fallback {reason:?}")
            }
        };
        let expected = match &fixture.expect {
            Expect::Commit { commit } => format!("commit {commit:?}"),
            Expect::Set { set, cursor_utf16 } => format!("set {set:?} at {cursor_utf16}"),
            Expect::Fallback { fallback } => format!("fallback {fallback}"),
        };
        if got != expected {
            failures.push(format!("{}: expected {expected}, got {got}", fixture.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_missing_field_falls_back_with_the_transcript() {
    assert_eq!(
        decide(&snapshot("", 0, 0), None, "hello", WITH_IC),
        Decision::Fallback {
            reason: FallbackReason::NoField,
            transcript: "hello".into()
        }
    );
}

#[test]
fn long_fields_fall_back_because_android_may_have_truncated_them() {
    let reason_for = |units: usize| {
        let field = snapshot(&"😀".repeat(units / 2), 0, 0);
        decide(&field, Some(&field), "x", WITHOUT_IC)
    };
    assert!(matches!(reason_for(100_000), Decision::SetText { .. }));
    assert!(matches!(
        reason_for(100_002),
        Decision::Fallback {
            reason: FallbackReason::TextTooLong,
            ..
        }
    ));
}

#[test]
fn every_utf16_selection_is_either_spliced_exactly_or_rejected() {
    let text = "a😀é好👩‍👧z";
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = i32::try_from(units.len()).unwrap();
    for start in -2..=len + 2 {
        for end in -2..=len + 2 {
            let field = snapshot(text, start, end);
            let slices = usize::try_from(start)
                .ok()
                .zip(usize::try_from(end).ok())
                .filter(|(from, to)| from <= to)
                .and_then(|(from, to)| Some((units.get(..from)?, units.get(to..)?)))
                .and_then(|(a, b)| {
                    Some((String::from_utf16(a).ok()?, String::from_utf16(b).ok()?))
                });
            match (decide(&field, Some(&field), "X1", WITHOUT_IC), slices) {
                (Decision::SetText { full, .. }, Some((prefix, suffix))) => {
                    assert!(full.starts_with(&prefix), "{start}..{end}");
                    assert!(full.ends_with(&suffix), "{start}..{end}");
                }
                (
                    Decision::Fallback {
                        reason: FallbackReason::InvalidSelection,
                        ..
                    },
                    None,
                ) => {}
                (got, _) => panic!("{start}..{end}: {got:?}"),
            }
        }
    }
}

#[test]
fn verify_tells_whether_the_text_landed() {
    let before = snapshot("Hi, bye", 2, 2);
    for (caps, transcript, landed) in [
        (WITH_IC, "there", "Hi there, bye"),
        (WITHOUT_IC, "there", "Hi there, bye"),
        // The trailing full stop must not be stripped a second time.
        (WITH_IC, "there..", "Hi there., bye"),
    ] {
        let decision = decide(&before, Some(&before), transcript, caps);
        let landed_with_space = format!("{landed} ");
        assert!(
            verify(&decision, &before, &snapshot(landed, 8, 8)),
            "{landed}"
        );
        assert!(verify(
            &decision,
            &before,
            &snapshot(&landed_with_space, 8, 8)
        ));
        assert!(!verify(&decision, &before, &before), "nothing was inserted");
        assert!(!verify(&decision, &before, &snapshot("", 0, 0)));
    }
    let fallback = decide(&before, None, "there", WITH_IC);
    assert!(!verify(
        &fallback,
        &before,
        &snapshot("Hi there, bye", 8, 8)
    ));
}

#[test]
fn debug_never_contains_user_text() {
    let field = snapshot("private ", 8, 8);
    let decisions = [
        decide(&field, Some(&field), "secret", WITH_IC),
        decide(&field, Some(&field), "secret", WITHOUT_IC),
        decide(&field, None, "secret", WITH_IC),
    ];
    let printed = format!("{field:?} {decisions:?}");
    assert!(!printed.contains("private"), "{printed}");
    assert!(!printed.contains("secret"), "{printed}");
}
