use serde::Deserialize;
use wispr_core::text::join_parts;

#[derive(Deserialize)]
struct Fixture {
    name: String,
    before: String,
    transcript: String,
    after: String,
    insert: String,
    #[allow(dead_code)]
    known_limitation: Option<bool>,
    #[allow(dead_code)]
    note: Option<String>,
}

#[test]
fn joins_text_according_to_shared_fixtures() {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!("fixtures/join.json"))
        .expect("join fixtures should be valid JSON");

    let mut failures = Vec::new();
    for fixture in &fixtures {
        let joined = join_parts(&fixture.before, &fixture.transcript, &fixture.after);
        assert_eq!(joined.prefix, fixture.before, "{}: prefix", fixture.name);
        assert_eq!(joined.suffix, fixture.after, "{}: suffix", fixture.name);
        assert_eq!(
            joined.full(),
            format!("{}{}{}", fixture.before, joined.insert, fixture.after),
            "{}: full",
            fixture.name
        );
        if joined.insert != fixture.insert {
            failures.push(format!(
                "{}: expected {:?}, got {:?}",
                fixture.name, fixture.insert, joined.insert
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
