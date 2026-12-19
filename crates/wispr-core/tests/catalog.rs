use std::fs;
use wispr_core::catalog;
use wispr_core::manifest::ModelManifest;

fn model(id: &str, engine_type: &str, threshold: Option<u64>) -> serde_json::Value {
    serde_json::json!({
        "id": id, "tier": "lite", "languages": ["en"], "license": "test", "attribution": "test",
        "recommend_min_ram_bytes": threshold,
        "engine": {"type": engine_type, "model": "model.bin", "tokens": "model.bin"},
        "files": [{"name":"model.bin", "url":"https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/model.bin", "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "size_bytes":4}]
    })
}

fn list(revision: u32, models: Vec<serde_json::Value>) -> String {
    serde_json::json!({"version": 1, "revision": revision, "models": models}).to_string()
}

fn ids(manifest: &ModelManifest) -> Vec<&str> {
    manifest
        .models()
        .iter()
        .map(|entry| entry.id().as_str())
        .collect()
}

fn bundled(revision: u32) -> ModelManifest {
    ModelManifest::parse(&list(revision, vec![model("bundled", "nemo-ctc", Some(0))]))
        .expect("bundled test list")
}

#[test]
fn revision_defaults_to_zero_and_the_bundled_list_has_one() {
    let without = serde_json::json!({"version": 1, "models": [model("a", "nemo-ctc", Some(0))]});
    let parsed = ModelManifest::parse(&without.to_string()).expect("no revision");
    assert_eq!(parsed.revision(), 0);
    assert!(ModelManifest::bundled().expect("bundled").revision() >= 1);
}

#[test]
fn newer_list_replaces_the_current_one_and_is_cached() {
    let dir = tempfile::tempdir().expect("dir");
    let cache = dir.path().join("catalog.json");
    let fetched = list(5, vec![model("newer", "nemo-ctc", Some(0))]);
    let refreshed = catalog::refresh(&bundled(1), &cache, &fetched)
        .expect("valid list")
        .expect("newer list");
    assert_eq!(ids(&refreshed), ["newer"]);
    let loaded = catalog::load(bundled(1), &cache).expect("load cache");
    assert_eq!(loaded, refreshed);
}

#[test]
fn older_or_equal_revision_is_ignored_and_not_cached() {
    let dir = tempfile::tempdir().expect("dir");
    let cache = dir.path().join("catalog.json");
    for revision in [1, 2] {
        let fetched = list(revision, vec![model("older", "nemo-ctc", Some(0))]);
        assert_eq!(
            catalog::refresh(&bundled(2), &cache, &fetched).expect("valid list"),
            None
        );
    }
    assert!(!cache.exists());
    assert_eq!(
        ids(&catalog::load(bundled(2), &cache).expect("no cache")),
        ["bundled"]
    );
}

#[test]
fn cached_list_older_than_the_bundled_one_is_not_used() {
    let dir = tempfile::tempdir().expect("dir");
    let cache = dir.path().join("catalog.json");
    catalog::refresh(
        &bundled(1),
        &cache,
        &list(3, vec![model("cached", "nemo-ctc", Some(0))]),
    )
    .expect("valid")
    .expect("newer");
    assert_eq!(
        ids(&catalog::load(bundled(4), &cache).expect("load")),
        ["bundled"]
    );
    assert_eq!(
        ids(&catalog::load(bundled(2), &cache).expect("load")),
        ["cached"]
    );
}

#[test]
fn broken_or_oversized_list_is_an_error_and_keeps_the_cache() {
    let dir = tempfile::tempdir().expect("dir");
    let cache = dir.path().join("catalog.json");
    let good = list(3, vec![model("good", "nemo-ctc", Some(0))]);
    let current = catalog::refresh(&bundled(1), &cache, &good)
        .expect("valid")
        .expect("newer");
    let oversized = format!(
        "{}{}",
        list(9, vec![model("big", "nemo-ctc", Some(0))]),
        " ".repeat(1024 * 1024)
    );
    let invalid_entry = list(9, vec![model("../bad", "nemo-ctc", Some(0))]);
    for broken in ["{", "", "null", oversized.as_str(), invalid_entry.as_str()] {
        assert!(
            catalog::refresh(&current, &cache, broken).is_err(),
            "accepted {broken:.20}"
        );
    }
    assert_eq!(
        fs::read_to_string(&cache).expect("cache"),
        current.to_json().expect("json")
    );
}

#[test]
fn fetched_entries_with_an_unknown_engine_are_hidden_but_the_bundled_parser_stays_strict() {
    let models = vec![
        model("known", "nemo-ctc", Some(0)),
        model("future", "whisper-v9", Some(1)),
    ];
    let fetched = ModelManifest::parse_fetched(&list(2, models.clone())).expect("lenient");
    assert_eq!(ids(&fetched), ["known"]);
    assert!(ModelManifest::parse(&list(2, models)).is_err());
    let bad_field = serde_json::json!({"version": 1, "revision": 2, "models": [
        model("known", "nemo-ctc", Some(0)),
        {"id": "x", "tier": "lite", "languages": ["en"], "license": "t", "attribution": "t", "recommend_min_ram_bytes": null,
         "engine": {"type": "nemo-ctc", "model": "m", "tokens": "m", "extra": 1}, "files": []}
    ]});
    assert!(
        ModelManifest::parse_fetched(&bad_field.to_string()).is_err(),
        "only unknown types are skipped"
    );
}

#[test]
fn corrupt_cache_is_an_error_for_the_caller_to_report() {
    let dir = tempfile::tempdir().expect("dir");
    let cache = dir.path().join("catalog.json");
    fs::write(&cache, "{").expect("write");
    assert!(catalog::load(bundled(1), &cache).is_err());
}
