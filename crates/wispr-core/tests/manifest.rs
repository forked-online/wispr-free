use wispr_core::manifest::{Engine, ModelManifest, Tier};

fn file(name: &str, url: &str, size_bytes: u64) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "url": url,
        "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "size_bytes": size_bytes
    })
}

fn entry(id: &str, engine: serde_json::Value, files: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "tier": "standard",
        "recommend_min_ram_bytes": 3_500_000_000u64,
        "languages": ["en"],
        "license": "CC-BY-4.0",
        "attribution": "NVIDIA Parakeet, converted and quantized",
        "engine": engine,
        "files": files
    })
}

fn nemo_engine() -> serde_json::Value {
    serde_json::json!({
        "type": "nemo-transducer",
        "encoder": "encoder.onnx",
        "decoder": "decoder.onnx",
        "joiner": "joiner.onnx",
        "tokens": "tokens.txt"
    })
}

fn valid_entry() -> serde_json::Value {
    entry(
        "parakeet-en",
        nemo_engine(),
        ["encoder.onnx", "decoder.onnx", "joiner.onnx", "tokens.txt"]
            .into_iter()
            .map(|name| file(name, &format!("https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/{name}"), 1024))
            .collect(),
    )
}

fn manifest_with(entry: serde_json::Value) -> String {
    serde_json::json!({ "version": 1, "models": [entry] }).to_string()
}

#[test]
fn rejects_manifest_fields_and_bounds() {
    let mut cases: Vec<(&str, String, &str)> = Vec::new();
    let base = valid_entry();
    let rejected_tiers = ["unknown", "High", ""];
    for tier in rejected_tiers {
        let mut value = base.clone();
        value["tier"] = serde_json::json!(tier);
        cases.push(("tier", manifest_with(value), "tier"));
    }
    for id in [
        "Upper",
        "has space",
        "",
        ".",
        "..",
        "a.b",
        "a/b",
        "a".repeat(65).as_str(),
    ] {
        let mut value = base.clone();
        value["id"] = serde_json::json!(id);
        cases.push(("id", manifest_with(value), "id"));
    }
    let mut value = base.clone();
    value["files"] = serde_json::json!([]);
    cases.push(("files", manifest_with(value), "files"));
    for size in [0u64, 2 * 1024 * 1024 * 1024 + 1] {
        let mut value = base.clone();
        value["files"][0]["size_bytes"] = serde_json::json!(size);
        cases.push(("size_bytes", manifest_with(value), "size_bytes"));
    }
    for digest in ["ABCDEF", "g".repeat(64).as_str(), "0".repeat(63).as_str()] {
        let mut value = base.clone();
        value["files"][0]["sha256"] = serde_json::json!(digest);
        cases.push(("sha256", manifest_with(value), "sha256"));
    }
    for name in [
        "../x",
        "a/b",
        "/abs",
        "x\0y",
        ".",
        "..",
        "",
        ".hidden",
        "a\\b",
        "bad name",
        "x\ny",
        &"a".repeat(129),
    ] {
        let mut value = base.clone();
        value["files"][0]["name"] = serde_json::json!(name);
        cases.push(("name", manifest_with(value), "name"));
    }
    for url in [
        "http://huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/f",
        "https://huggingface.co/x/resolve/main/f",
        "https://example.com/x/resolve/0123456789abcdef0123456789abcdef01234567/f",
        "https://user@huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/f",
        "https://huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/f?q=1",
        "https://huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/../main/f",
        "https://huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/%2e%2e/main/f",
        "https://huggingface.co/x/resolve/0123456789abcdef0123456789abcdef01234567/",
    ] {
        let mut value = base.clone();
        value["files"][0]["url"] = serde_json::json!(url);
        cases.push(("url", manifest_with(value), "url"));
    }
    for field in ["languages", "license", "attribution"] {
        let mut value = base.clone();
        value[field] = if field == "languages" {
            serde_json::json!([])
        } else {
            serde_json::json!("")
        };
        cases.push((field, manifest_with(value), field));
    }
    let mut invalid_language = base.clone();
    invalid_language["languages"] = serde_json::json!(["en_US"]);
    cases.push((
        "invalid language tag",
        manifest_with(invalid_language),
        "languages",
    ));
    let mut duplicate = valid_entry();
    duplicate["files"][1] = duplicate["files"][0].clone();
    cases.push(("duplicate file names", manifest_with(duplicate), "files"));
    let duplicate_models =
        serde_json::json!({"version":1,"models":[base.clone(),base.clone()]}).to_string();
    cases.push(("duplicate ids", duplicate_models, "id"));
    let mut oversized = valid_entry();
    for idx in 0..4 {
        oversized["files"][idx]["size_bytes"] = serde_json::json!(600_000_000u64);
    }
    cases.push(("total size", manifest_with(oversized), "size_bytes"));
    let mut missing_role = base.clone();
    missing_role["engine"]["encoder"] = serde_json::json!("missing.onnx");
    cases.push(("engine role", manifest_with(missing_role), "engine"));
    let mut unknown = base.clone();
    unknown["mystery"] = serde_json::json!(true);
    cases.push(("unknown field", manifest_with(unknown), "mystery"));
    let unsupported_version = serde_json::json!({"version":2,"models":[]}).to_string();
    cases.push(("version", unsupported_version, "version"));
    let mut unknown_engine = base.clone();
    unknown_engine["engine"]["type"] = serde_json::json!("other");
    cases.push(("engine type", manifest_with(unknown_engine), "engine.type"));

    for (case, json, field) in cases {
        let error = ModelManifest::parse(&json).expect_err(case);
        let message = error.to_string();
        assert!(
            message.contains(field),
            "{case}: {message} must name {field}"
        );
    }
}

#[test]
fn unknown_field_error_is_not_blamed_on_another_field() {
    let mut value = valid_entry();
    value["mystery"] = serde_json::json!(true);
    let message = ModelManifest::parse(&manifest_with(value))
        .expect_err("unknown field")
        .to_string();
    assert!(
        message.starts_with("invalid manifest: unknown field `mystery`"),
        "{message}"
    );
}

#[test]
fn rejects_manifest_over_one_mib() {
    let json = " ".repeat(1024 * 1024 + 1);
    let error = ModelManifest::parse(&json).expect_err("oversized input");
    assert!(error.to_string().contains("manifest"));
}

#[test]
fn accepts_and_round_trips_realistic_manifest() {
    let parsed = ModelManifest::parse(&manifest_with(valid_entry())).expect("valid manifest");
    assert_eq!(parsed.version(), 1);
    assert_eq!(parsed.models()[0].tier(), Tier::Standard);
    assert!(matches!(
        parsed.models()[0].engine(),
        Engine::NemoTransducer { .. }
    ));
    let encoded = parsed.to_json().expect("serialize validated manifest");
    let reparsed = ModelManifest::parse(&encoded).expect("round trip");
    assert_eq!(reparsed, parsed);
}

#[test]
fn bundled_manifest_contains_each_english_tier_once() {
    let manifest = ModelManifest::bundled().expect("bundled manifest is valid");
    assert_eq!(manifest.models().len(), 3);
    assert_eq!(
        manifest.recommendation_evidence(),
        Some("research/bench-laptop-i5-1135g7.md (2026-12-16)")
    );

    let tiers = manifest
        .models()
        .iter()
        .map(|model| model.tier())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(tiers, [Tier::High, Tier::Standard, Tier::Lite].into());
}

#[test]
fn recommends_highest_threshold_that_fits_or_lowest_threshold_below_all() {
    let mut standard = valid_entry();
    standard["id"] = serde_json::json!("standard");
    standard["recommend_min_ram_bytes"] = serde_json::json!(3_500_000_000u64);
    let mut lite = valid_entry();
    lite["id"] = serde_json::json!("lite");
    lite["recommend_min_ram_bytes"] = serde_json::json!(0u64);
    let mut high = valid_entry();
    high["id"] = serde_json::json!("high");
    high["recommend_min_ram_bytes"] = serde_json::json!(u64::MAX);
    let manifest = ModelManifest::parse(
        &serde_json::json!({"version":1,"models":[standard,lite,high]}).to_string(),
    )
    .expect("valid threshold manifest");
    let recommend = |ram| manifest.recommend(ram).expect("a model").id().as_str();
    assert_eq!(recommend(0), "lite");
    assert_eq!(recommend(3_499_999_999), "lite");
    assert_eq!(recommend(3_500_000_000), "standard");
    assert_eq!(recommend(u64::MAX), "high");
}

#[test]
fn threshold_null_is_never_chosen_and_thresholds_must_be_present_and_distinct() {
    let mut high = valid_entry();
    high["id"] = serde_json::json!("high");
    high["recommend_min_ram_bytes"] = serde_json::Value::Null;
    let mut lite = valid_entry();
    lite["id"] = serde_json::json!("lite");
    lite["recommend_min_ram_bytes"] = serde_json::json!(0u64);
    let json = serde_json::json!({"version":1,"models":[high.clone(),lite.clone()]}).to_string();
    let manifest = ModelManifest::parse(&json).expect("one threshold exists");
    assert_eq!(
        manifest
            .recommend(u64::MAX)
            .map(|model| model.id().as_str()),
        Some("lite")
    );
    let none = serde_json::json!({"version":1,"models":[high.clone(),{
        "id":"other","tier":"lite","languages":["en"],"license":"test","attribution":"test",
        "recommend_min_ram_bytes":null,"engine":high["engine"],"files":high["files"]
    }]})
    .to_string();
    assert!(ModelManifest::parse(&none).is_err());
    lite["recommend_min_ram_bytes"] = serde_json::json!(0u64);
    let duplicate = serde_json::json!({"version":1,"models":[lite,{
        "id":"other","tier":"lite","languages":["en"],"license":"test","attribution":"test",
        "recommend_min_ram_bytes":0,"engine":high["engine"],"files":high["files"]
    }]})
    .to_string();
    assert!(ModelManifest::parse(&duplicate).is_err());
    let mut missing_field = valid_entry();
    missing_field
        .as_object_mut()
        .expect("object")
        .remove("recommend_min_ram_bytes");
    assert!(ModelManifest::parse(&manifest_with(missing_field)).is_err());
}
