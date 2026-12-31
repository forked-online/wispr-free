use wispr_core::manifest::{Engine, Icon, ModelKind, ModelManifest, Status, Tier};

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
    assert_eq!(
        manifest
            .models()
            .iter()
            .filter(|model| model.kind() == ModelKind::Stt && model.status() == Status::Stable)
            .count(),
        3
    );
    assert_eq!(
        manifest.recommendation_evidence(),
        Some("research/bench-laptop-i5-1135g7.md (2026-12-16)")
    );

    let tiers = manifest
        .models()
        .iter()
        .filter(|model| model.kind() == ModelKind::Stt && model.status() == Status::Stable)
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

fn ctc_entry(id: &str, engine_type: &str) -> serde_json::Value {
    entry(
        id,
        serde_json::json!({"type": engine_type, "model": "model.int8.onnx", "tokens": "tokens.txt"}),
        ["model.int8.onnx", "tokens.txt"]
            .into_iter()
            .map(|name| file(name, &format!("https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/{name}"), 1024))
            .collect(),
    )
}

#[test]
fn parses_nemo_ctc_and_omnilingual_ctc_engines() {
    for (engine_type, id) in [("nemo-ctc", "hindi"), ("omnilingual-ctc", "omni")] {
        let parsed = ModelManifest::parse(&manifest_with(ctc_entry(id, engine_type)))
            .unwrap_or_else(|error| panic!("{engine_type}: {error}"));
        let engine = parsed.models()[0].engine();
        let (model, tokens) = match engine {
            Engine::NemoCtc { model, tokens } if engine_type == "nemo-ctc" => (model, tokens),
            Engine::OmnilingualCtc { model, tokens } if engine_type == "omnilingual-ctc" => {
                (model, tokens)
            }
            other => panic!("{engine_type} parsed as {other:?}"),
        };
        assert_eq!(model.as_str(), "model.int8.onnx");
        assert_eq!(tokens.as_str(), "tokens.txt");
        let reparsed =
            ModelManifest::parse(&parsed.to_json().expect("serialize")).expect("round trip");
        assert_eq!(reparsed, parsed);

        let mut missing_file = ctc_entry(id, engine_type);
        missing_file["engine"]["model"] = serde_json::json!("other.onnx");
        let error =
            ModelManifest::parse(&manifest_with(missing_file)).expect_err("role without file");
        assert!(error.to_string().contains("engine"), "{error}");

        let mut unsafe_name = ctc_entry(id, engine_type);
        unsafe_name["engine"]["tokens"] = serde_json::json!("../tokens.txt");
        assert!(ModelManifest::parse(&manifest_with(unsafe_name)).is_err());
    }
}

#[test]
fn status_defaults_to_stable_and_accepts_testing_only() {
    let parsed = ModelManifest::parse(&manifest_with(valid_entry())).expect("no status");
    assert_eq!(parsed.models()[0].status(), Status::Stable);

    let mut testing = valid_entry();
    testing["id"] = serde_json::json!("testing");
    testing["status"] = serde_json::json!("testing");
    let parsed = ModelManifest::parse(
        &serde_json::json!({"version":1,"models":[valid_entry(),testing]}).to_string(),
    )
    .expect("testing status");
    assert_eq!(parsed.models()[1].status(), Status::Testing);
    let reparsed = ModelManifest::parse(&parsed.to_json().expect("serialize")).expect("round trip");
    assert_eq!(reparsed, parsed);

    for bad in ["beta", "Testing", ""] {
        let mut value = valid_entry();
        value["status"] = serde_json::json!(bad);
        let error = ModelManifest::parse(&manifest_with(value)).expect_err("bad status");
        assert!(error.to_string().contains("status"), "{bad}: {error}");
    }
    let mut value = valid_entry();
    value["status"] = serde_json::json!(1);
    assert!(ModelManifest::parse(&manifest_with(value)).is_err());
}

#[test]
fn recommend_never_picks_a_testing_model() {
    let mut lite = valid_entry();
    lite["id"] = serde_json::json!("lite");
    lite["recommend_min_ram_bytes"] = serde_json::json!(0u64);
    let mut testing = valid_entry();
    testing["id"] = serde_json::json!("testing");
    testing["status"] = serde_json::json!("testing");
    testing["recommend_min_ram_bytes"] = serde_json::json!(1_000u64);
    let manifest = ModelManifest::parse(
        &serde_json::json!({"version":1,"models":[lite.clone(),testing.clone()]}).to_string(),
    )
    .expect("valid manifest");
    assert_eq!(
        manifest
            .recommend(u64::MAX)
            .map(|model| model.id().as_str()),
        Some("lite")
    );

    let only_testing = serde_json::json!({"version":1,"models":[testing]}).to_string();
    assert!(
        ModelManifest::parse(&only_testing).is_err(),
        "a stable model must have a threshold"
    );
}

#[test]
fn bundled_testing_models_are_the_indian_language_ones_tinyasr_and_the_larger_voices() {
    let manifest = ModelManifest::bundled().expect("bundled manifest is valid");
    let testing: Vec<(&str, &[String])> = manifest
        .models()
        .iter()
        .filter(|model| model.status() == Status::Testing)
        .map(|model| (model.id().as_str(), model.languages()))
        .collect();
    assert_eq!(
        testing.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [
            "indicconformer-hi-ctc-int8",
            "indicconformer-ta-ctc-int8",
            "omnilingual-asr-300m-ctc-int8",
            "supertonic-3-tts-int8",
            "kokoro-int8-en-v1-0",
            "tinyasr-en-es-it-pt",
            "tinyasr-hi-mr-ur",
            "tinyasr-ta-te-kn-ml",
            "tinyasr-gu-bn-pa-si-or-as"
        ]
    );
    assert_eq!(testing[0].1, ["hi"]);
    assert_eq!(testing[1].1, ["ta"]);
    for model in manifest
        .models()
        .iter()
        .filter(|m| m.status() == Status::Testing)
    {
        assert_eq!(model.recommend_min_ram_bytes(), None, "{}", model.id());
    }
}

#[test]
fn icon_and_name_are_optional_and_checked() {
    let parsed = ModelManifest::parse(&manifest_with(valid_entry())).expect("no icon or name");
    assert_eq!(parsed.models()[0].icon(), None);
    assert_eq!(parsed.models()[0].name(), None);

    let mut value = valid_entry();
    value["icon"] = serde_json::json!("bird");
    value["name"] = serde_json::json!("  Most accurate ");
    let parsed = ModelManifest::parse(&manifest_with(value)).expect("icon and name");
    assert_eq!(parsed.models()[0].icon(), Some(Icon::Bird));
    assert_eq!(parsed.models()[0].name(), Some("Most accurate"));
    let reparsed = ModelManifest::parse(&parsed.to_json().expect("serialize")).expect("round trip");
    assert_eq!(reparsed, parsed);

    for (icon, expected) in [
        ("bird", Icon::Bird),
        ("moon", Icon::Moon),
        ("deva", Icon::Deva),
        ("tamil", Icon::Tamil),
        ("globe", Icon::Globe),
    ] {
        let mut value = valid_entry();
        value["icon"] = serde_json::json!(icon);
        let parsed = ModelManifest::parse(&manifest_with(value)).expect(icon);
        assert_eq!(parsed.models()[0].icon(), Some(expected));
    }

    for bad in ["rocket", "Bird", "", "<svg/>"] {
        let mut value = valid_entry();
        value["icon"] = serde_json::json!(bad);
        assert!(
            ModelManifest::parse(&manifest_with(value)).is_err(),
            "{bad}"
        );
    }
    for bad in [String::new(), "   ".into(), "x".repeat(41)] {
        let mut value = valid_entry();
        value["name"] = serde_json::json!(bad);
        let error = ModelManifest::parse(&manifest_with(value)).expect_err("bad name");
        assert!(error.to_string().contains("name"), "{error}");
    }
    let mut value = valid_entry();
    value["name"] = serde_json::json!("ई".repeat(40));
    assert!(
        ModelManifest::parse(&manifest_with(value)).is_ok(),
        "40 characters, not bytes"
    );
}

#[test]
fn a_fetched_list_treats_an_unknown_icon_as_none() {
    let mut value = valid_entry();
    value["icon"] = serde_json::json!("rocket");
    value["name"] = serde_json::json!("New");
    let parsed = ModelManifest::parse_fetched(&manifest_with(value)).expect("lenient icon");
    assert_eq!(parsed.models()[0].icon(), None);
    assert_eq!(parsed.models()[0].name(), Some("New"));

    let mut value = valid_entry();
    value["icon"] = serde_json::json!("moon");
    let parsed = ModelManifest::parse_fetched(&manifest_with(value)).expect("known icon");
    assert_eq!(parsed.models()[0].icon(), Some(Icon::Moon));

    let mut value = valid_entry();
    value["name"] = serde_json::json!("");
    assert!(
        ModelManifest::parse_fetched(&manifest_with(value)).is_err(),
        "names stay strict"
    );
}

#[test]
fn bundled_models_all_have_a_name_and_the_dictation_ones_an_icon() {
    let manifest = ModelManifest::bundled().expect("bundled manifest is valid");
    let shown: Vec<(&str, Option<Icon>, Option<&str>)> = manifest
        .models()
        .iter()
        .map(|model| (model.id().as_str(), model.icon(), model.name()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "parakeet-tdt-0-6b-v2-int8",
                Some(Icon::Bird),
                Some("Most accurate")
            ),
            ("parakeet-tdt-110m-int8", Some(Icon::Bird), Some("Balanced")),
            ("moonshine-tiny-en-v2", Some(Icon::Moon), Some("Light")),
            (
                "indicconformer-hi-ctc-int8",
                Some(Icon::Deva),
                Some("Hindi")
            ),
            (
                "indicconformer-ta-ctc-int8",
                Some(Icon::Tamil),
                Some("Tamil")
            ),
            (
                "omnilingual-asr-300m-ctc-int8",
                Some(Icon::Globe),
                Some("Many languages")
            ),
            // Icons are drawn only in the dictation bubble's menu, which never lists voices.
            ("supertonic-tts-int8", None, Some("Supertonic")),
            ("supertonic-3-tts-int8", None, Some("Supertonic 3")),
            ("kokoro-int8-en-v1-0", None, Some("Kokoro")),
            (
                "tinyasr-en-es-it-pt",
                Some(Icon::Globe),
                Some("TinyASR English")
            ),
            ("tinyasr-hi-mr-ur", Some(Icon::Deva), Some("TinyASR Hindi")),
            (
                "tinyasr-ta-te-kn-ml",
                Some(Icon::Tamil),
                Some("TinyASR South Indian")
            ),
            (
                "tinyasr-gu-bn-pa-si-or-as",
                Some(Icon::Globe),
                Some("TinyASR Indic")
            ),
        ]
    );
}

fn whisper_entry() -> serde_json::Value {
    entry(
        "whisper-tiny-en",
        serde_json::json!({
            "type": "whisper",
            "encoder": "tiny.en-encoder.int8.onnx",
            "decoder": "tiny.en-decoder.int8.onnx",
            "tokens": "tiny.en-tokens.txt"
        }),
        ["tiny.en-encoder.int8.onnx", "tiny.en-decoder.int8.onnx", "tiny.en-tokens.txt"]
            .into_iter()
            .map(|name| file(name, &format!("https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/{name}"), 1024))
            .collect(),
    )
}

#[test]
fn parses_and_round_trips_whisper_engine() {
    let parsed = ModelManifest::parse(&manifest_with(whisper_entry())).expect("whisper parses");
    let Engine::Whisper {
        encoder,
        decoder,
        tokens,
    } = parsed.models()[0].engine()
    else {
        panic!("parsed as {:?}", parsed.models()[0].engine());
    };
    assert_eq!(encoder.as_str(), "tiny.en-encoder.int8.onnx");
    assert_eq!(decoder.as_str(), "tiny.en-decoder.int8.onnx");
    assert_eq!(tokens.as_str(), "tiny.en-tokens.txt");
    let reparsed = ModelManifest::parse(&parsed.to_json().expect("serialize")).expect("round trip");
    assert_eq!(reparsed, parsed);

    let mut missing_file = whisper_entry();
    missing_file["engine"]["decoder"] = serde_json::json!("other.onnx");
    let error = ModelManifest::parse(&manifest_with(missing_file)).expect_err("role without file");
    assert!(error.to_string().contains("engine"), "{error}");

    let mut unsafe_name = whisper_entry();
    unsafe_name["engine"]["encoder"] = serde_json::json!("../encoder.onnx");
    assert!(ModelManifest::parse(&manifest_with(unsafe_name)).is_err());
}

fn supertonic_entry() -> serde_json::Value {
    entry(
        "supertonic-tts-int8",
        serde_json::json!({
            "type": "supertonic",
            "duration_predictor": "duration_predictor.int8.onnx",
            "text_encoder": "text_encoder.int8.onnx",
            "vector_estimator": "vector_estimator.int8.onnx",
            "vocoder": "vocoder.int8.onnx",
            "tts_json": "tts.json",
            "unicode_indexer": "unicode_indexer.bin",
            "voice_style": "voice.bin"
        }),
        [
            "duration_predictor.int8.onnx",
            "text_encoder.int8.onnx",
            "vector_estimator.int8.onnx",
            "vocoder.int8.onnx",
            "tts.json",
            "unicode_indexer.bin",
            "voice.bin",
        ]
        .into_iter()
        .map(|name| {
            file(
                name,
                &format!("https://huggingface.co/example/supertonic/resolve/0123456789abcdef0123456789abcdef01234567/{name}"),
                1024,
            )
        })
        .collect(),
    )
}

fn kokoro_entry() -> serde_json::Value {
    entry(
        "kokoro-int8-en-v1-0",
        serde_json::json!({
            "type": "kokoro",
            "model": "model.int8.onnx",
            "voices": "voices.bin",
            "tokens": "tokens.txt",
            "lexicon": "lexicon-us-en.txt"
        }),
        [
            "model.int8.onnx",
            "voices.bin",
            "tokens.txt",
            "lexicon-us-en.txt",
        ]
        .into_iter()
        .map(|name| {
            file(
                name,
                &format!("https://huggingface.co/example/kokoro/resolve/0123456789abcdef0123456789abcdef01234567/{name}"),
                1024,
            )
        })
        .collect(),
    )
}

#[test]
fn parses_and_round_trips_supertonic_and_kokoro_tts_engines() {
    use wispr_core::manifest::ModelKind;

    let mut stt = whisper_entry();
    stt["recommend_min_ram_bytes"] = serde_json::json!(0);
    let mut sup = supertonic_entry();
    sup["recommend_min_ram_bytes"] = serde_json::json!(0);
    let mut kok = kokoro_entry();
    kok["status"] = serde_json::json!("testing");
    kok["recommend_min_ram_bytes"] = serde_json::json!(null);

    let json = serde_json::json!({
        "version": 1,
        "models": [stt, sup, kok]
    })
    .to_string();
    let parsed = ModelManifest::parse(&json).expect("mixed STT and TTS manifest parses");
    assert_eq!(parsed.models()[0].kind(), ModelKind::Stt);
    assert_eq!(parsed.models()[1].kind(), ModelKind::Tts);
    assert_eq!(parsed.models()[2].kind(), ModelKind::Tts);

    assert_eq!(
        parsed.recommend(4_000_000_000).map(|m| m.id().as_str()),
        Some("whisper-tiny-en")
    );
    assert_eq!(
        parsed
            .recommend_for(ModelKind::Tts, 4_000_000_000)
            .map(|m| m.id().as_str()),
        Some("supertonic-tts-int8")
    );

    // Round-trip keeps no extra top-level "kind" field on serialized entries (v0.1.0 compat).
    let serialized = parsed.to_json().expect("serialize");
    let raw: serde_json::Value = serde_json::from_str(&serialized).expect("json");
    for model in raw["models"].as_array().expect("models array") {
        assert!(
            model.get("kind").is_none(),
            "entries must not carry a top-level kind field that breaks v0.1.0 deny_unknown_fields"
        );
    }
    assert_eq!(ModelManifest::parse(&serialized).expect("reparse"), parsed);

    // Missing engine role file fails.
    let mut broken = kokoro_entry();
    broken["engine"]["lexicon"] = serde_json::json!("missing.txt");
    let err = ModelManifest::parse(
        &serde_json::json!({
            "version": 1,
            "models": [whisper_entry(), broken]
        })
        .to_string(),
    )
    .expect_err("missing lexicon file");
    assert!(err.to_string().contains("engine"), "{err}");
}

fn tinyasr_entry(lid: Option<&str>) -> serde_json::Value {
    let mut engine = serde_json::json!({
        "type": "tiny-asr", "model": "fr-de.tzf.gz", "vad": "silero_vad.onnx.gz"
    });
    let mut names = vec!["fr-de.tzf.gz", "silero_vad.onnx.gz"];
    if let Some(lid) = lid {
        engine["lid"] = serde_json::json!(lid);
        names.push(lid);
    }
    entry(
        "tinyasr-fr-de",
        engine,
        names
            .into_iter()
            .map(|name| file(name, &format!("https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/models/{name}"), 1024))
            .collect(),
    )
}

#[test]
fn parses_and_round_trips_tinyasr_with_and_without_language_detection() {
    for lid in [Some("tinylid.bin.gz"), None] {
        let parsed =
            ModelManifest::parse(&manifest_with(tinyasr_entry(lid))).expect("tiny-asr parses");
        assert_eq!(parsed.models()[0].kind(), ModelKind::Stt);
        match parsed.models()[0].engine() {
            Engine::TinyAsr {
                model,
                vad,
                lid: got,
            } => {
                assert_eq!(model.as_str(), "fr-de.tzf.gz");
                assert_eq!(vad.as_str(), "silero_vad.onnx.gz");
                assert_eq!(got.as_ref().map(|name| name.as_str()), lid);
            }
            engine => panic!("not tiny-asr: {engine:?}"),
        }
        let json = parsed.to_json().expect("serialize");
        assert_eq!(json.contains("\"lid\""), lid.is_some());
        assert_eq!(ModelManifest::parse(&json).expect("round trip"), parsed);
    }
}

#[test]
fn every_tinyasr_role_must_be_a_listed_safe_file() {
    for role in ["model", "vad", "lid"] {
        for bad in ["missing.gz", "../x"] {
            let mut value = tinyasr_entry(Some("tinylid.bin.gz"));
            value["engine"][role] = serde_json::json!(bad);
            assert!(
                ModelManifest::parse(&manifest_with(value)).is_err(),
                "{role}={bad}"
            );
        }
    }
    let mut value = tinyasr_entry(None);
    value["engine"]["tokens"] = serde_json::json!("fr-de.tzf.gz");
    assert!(ModelManifest::parse(&manifest_with(value)).is_err());
}

#[test]
fn bundled_tinyasr_packs_are_the_pinned_files() {
    const VAD: (&str, u64, &str) = (
        "silero_vad.onnx.gz",
        1_936_861,
        "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    );
    const LID: (&str, u64, &str) = (
        "tinylid.bin.gz",
        3_877_996,
        "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
    );
    let packs = [
        (
            "en-es-it-pt",
            32_201_841,
            "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        ),
        (
            "hi-mr-ur",
            31_845_582,
            "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed",
        ),
        (
            "ta-te-kn-ml",
            38_749_394,
            "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853",
        ),
        (
            "gu-bn-pa-si-or-as",
            38_290_793,
            "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d",
        ),
    ];
    let manifest = ModelManifest::bundled().expect("bundled manifest is valid");
    let entries: Vec<_> = manifest
        .models()
        .iter()
        .filter(|model| matches!(model.engine(), Engine::TinyAsr { .. }))
        .collect();
    assert_eq!(entries.len(), packs.len());
    for (entry, (stem, size, sha256)) in entries.into_iter().zip(packs) {
        assert_eq!(entry.id().as_str(), format!("tinyasr-{stem}"));
        assert_eq!(entry.languages(), stem.split('-').collect::<Vec<_>>());
        assert_eq!(
            (entry.tier(), entry.license()),
            (Tier::Lite, "Apache-2.0"),
            "{stem}"
        );
        for credit in ["Telegram", "Apache-2.0", "Silero", "MIT"] {
            assert!(entry.attribution().contains(credit), "{stem}: {credit}");
        }
        let model = format!("{stem}.tzf.gz");
        let files: Vec<_> = entry
            .files()
            .iter()
            .map(|f| (f.name().as_str(), f.size_bytes(), f.sha256().as_str()))
            .collect();
        assert_eq!(files, [(model.as_str(), size, sha256), VAD, LID]);
        for file in entry.files() {
            assert_eq!(
                file.url().as_str(),
                format!("https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/{}", file.name().as_str())
            );
        }
    }
}

#[test]
fn bundled_voices_are_the_verified_files() {
    let manifest = ModelManifest::bundled().expect("bundled manifest is valid");
    assert_eq!(manifest.revision(), 4);
    let voices: Vec<_> = manifest
        .models()
        .iter()
        .filter(|model| model.kind() == ModelKind::Tts)
        .collect();
    let facts: Vec<_> = voices
        .iter()
        .map(|model| {
            (
                model.id().as_str(),
                model.tier(),
                model.status(),
                model.recommend_min_ram_bytes(),
                model.license(),
                model.files().len(),
                model.files().iter().map(|f| f.size_bytes()).sum::<u64>(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            (
                "supertonic-tts-int8",
                Tier::Standard,
                Status::Stable,
                Some(0),
                "OpenRAIL-M",
                7,
                96_404_644
            ),
            (
                "supertonic-3-tts-int8",
                Tier::High,
                Status::Testing,
                None,
                "OpenRAIL-M",
                7,
                145_295_768
            ),
            (
                "kokoro-int8-en-v1-0",
                Tier::High,
                Status::Testing,
                None,
                "Apache-2.0",
                4,
                148_419_067
            ),
        ]
    );
    for (voice, repo) in voices.iter().zip([
        "csukuangfj2/sherpa-onnx-supertonic-tts-int8-2026-03-06/resolve/5dec5897b86e2b293790eedb5e1f561a3295651f",
        "csukuangfj2/sherpa-onnx-supertonic-3-tts-int8-2026-05-11/resolve/cca5a0e6c96e1d2c720986bf7e75fcc81dee3ae4",
        "csukuangfj/kokoro-int8-multi-lang-v1_0/resolve/d384ef19c482b7ada4a247f3441a652c9c3a7c87",
    ]) {
        assert_eq!(voice.languages(), ["en"]);
        for file in voice.files() {
            assert_eq!(
                file.url().as_str(),
                format!("https://huggingface.co/{repo}/{}", file.name().as_str())
            );
        }
    }
    for ram in [0, u64::MAX] {
        let pick = |kind| manifest.recommend_for(kind, ram).map(|m| m.id().as_str());
        assert_eq!(pick(ModelKind::Tts), Some("supertonic-tts-int8"));
        assert_ne!(pick(ModelKind::Stt), Some("supertonic-tts-int8"));
    }
}

/// v0.1.0 is on phones and fetches this list from `main`. It drops entries whose engine it
/// doesn't know, then refuses the whole list if any other entry has a field it doesn't know.
#[test]
fn the_bundled_list_still_loads_in_v0_1_0() {
    const ENGINES: [&str; 4] = [
        "nemo-transducer",
        "moonshine-v2",
        "nemo-ctc",
        "omnilingual-ctc",
    ];
    let unknown_fields = |value: &serde_json::Value, known: &[&str]| -> Vec<String> {
        value
            .as_object()
            .expect("object")
            .keys()
            .filter(|key| !known.contains(&key.as_str()))
            .cloned()
            .collect()
    };
    let mut list: serde_json::Value =
        serde_json::from_str(include_str!("../assets/models.json")).expect("json");
    assert_eq!(
        unknown_fields(
            &list,
            &["version", "revision", "models", "recommendation_evidence"]
        ),
        Vec::<String>::new()
    );
    let models = list["models"].as_array_mut().expect("models");
    for model in models.iter() {
        let id = &model["id"];
        let known = [
            "id",
            "tier",
            "status",
            "icon",
            "name",
            "languages",
            "license",
            "attribution",
            "recommend_min_ram_bytes",
            "engine",
            "files",
        ];
        assert_eq!(unknown_fields(model, &known), Vec::<String>::new(), "{id}");
        for file in model["files"].as_array().expect("files") {
            let known = ["name", "url", "sha256", "size_bytes"];
            assert_eq!(unknown_fields(file, &known), Vec::<String>::new(), "{id}");
        }
    }
    let engine = |model: &serde_json::Value| model["engine"]["type"].as_str().map(str::to_owned);
    let dropped: Vec<_> = models
        .iter()
        .filter_map(engine)
        .filter(|engine| !ENGINES.contains(&engine.as_str()))
        .collect();
    assert_eq!(
        dropped,
        [
            "supertonic",
            "supertonic",
            "kokoro",
            "tiny-asr",
            "tiny-asr",
            "tiny-asr",
            "tiny-asr"
        ]
    );
    models.retain(|model| engine(model).is_some_and(|e| ENGINES.contains(&e.as_str())));

    let seen = ModelManifest::parse(&list.to_string()).expect("v0.1.0 accepts the rest");
    let bundled = ModelManifest::bundled().expect("bundled manifest is valid");
    let stt: Vec<_> = bundled
        .models()
        .iter()
        .filter(|model| {
            model.kind() == ModelKind::Stt && !matches!(model.engine(), Engine::TinyAsr { .. })
        })
        .cloned()
        .collect();
    assert_eq!(seen.models(), stt);
    assert_eq!(stt.len(), 6);
}
