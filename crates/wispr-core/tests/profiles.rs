use std::fs;
use wispr_core::profiles::{
    AiSettings, Profile, ProfileStore, MAX_NAME_CHARS, MAX_PROFILES, MAX_PROMPT_CHARS, PALETTE,
};
use wispr_core::rewrite::Provider;
use wispr_core::CoreError;

fn infos(root: &std::path::Path) -> Vec<(String, String)> {
    let mut entries: Vec<_> = fs::read_dir(root)
        .map(|entries| {
            entries
                .map(|entry| {
                    let entry = entry.expect("entry");
                    (
                        entry.file_name().to_string_lossy().into_owned(),
                        entry.path().to_string_lossy().into_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    entries
}

#[test]
fn defaults_on_first_read_use_the_prototype_texts() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let settings = store.load();
    assert!(!settings.enabled);
    assert_eq!(settings.provider, Provider::OpenRouter);
    assert_eq!(settings.active, "office");
    let names: Vec<&str> = settings
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, vec!["Office", "Friendly", "Vibe coding"]);
    assert_eq!(
        settings.profiles[0].guardrails,
        "Professional but human. Short sentences. No emojis. Never invent facts, dates or numbers I didn't say. Keep my meaning; fix grammar and word choice. Indian English is fine."
    );
    assert_eq!(settings.profiles[1].guardrails, "Casual, warm, short");
    assert!(settings.profiles[2]
        .guardrails
        .starts_with("I'm describing a software problem or task out loud for an AI coding agent."));
    assert_eq!(settings.profiles[2].id, "vibe-coding");
    assert!(settings
        .profiles
        .iter()
        .all(|profile| profile.model.is_none()));
    assert!(
        !store.path().exists(),
        "reading defaults must not write yet"
    );
}

#[test]
fn save_round_trips_and_writes_the_json_contract() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let custom = AiSettings {
        enabled: true,
        provider: Provider::OpenCodeGo,
        active: "friendly".into(),
        profiles: vec![
            Profile {
                id: "office".into(),
                name: "Office".into(),
                guardrails: "Clear.".into(),
                model: Some("openai/gpt-4o-mini".into()),
                color: None,
            },
            Profile {
                id: "friendly".into(),
                name: "Friendly".into(),
                guardrails: String::new(),
                model: None,
                color: None,
            },
        ],
    };
    let saved = store.save(&custom).expect("save");
    assert_eq!(saved, custom);
    assert_eq!(store.load(), custom);

    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(store.path()).expect("profiles.json")).expect("json");
    assert_eq!(
        raw,
        serde_json::json!({
            "version": 2,
            "enabled": true,
            "provider": "opencode-go",
            "active": "friendly",
            "profiles": [
                {"id": "office", "name": "Office", "guardrails": "Clear.", "model": "openai/gpt-4o-mini"},
                {"id": "friendly", "name": "Friendly", "guardrails": "", "model": null}
            ]
        })
    );
    assert!(
        !root.path().join(".tmp-profiles.json").exists(),
        "atomic replace leaves no temp file: {:?}",
        infos(root.path())
    );
}

#[test]
fn names_prompts_and_models_are_capped_in_characters_and_trimmed() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let mut settings = store.load();
    settings.profiles[0].name = format!(" {} ", "n".repeat(MAX_NAME_CHARS));
    settings.profiles[0].guardrails = "é".repeat(MAX_PROMPT_CHARS);
    settings.profiles[0].model = Some("  model/name  ".into());
    let saved = store.save(&settings).expect("boundary values fit");
    assert_eq!(saved.profiles[0].name.chars().count(), MAX_NAME_CHARS);
    assert_eq!(saved.profiles[0].name, "n".repeat(MAX_NAME_CHARS));
    assert_eq!(saved.profiles[0].model.as_deref(), Some("model/name"));
    assert_eq!(
        saved.profiles[0].guardrails.chars().count(),
        MAX_PROMPT_CHARS
    );

    let mut too_long_name = saved.clone();
    too_long_name.profiles[0].name = "n".repeat(MAX_NAME_CHARS + 1);
    assert!(matches!(
        store.save(&too_long_name),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut blank_name = saved.clone();
    blank_name.profiles[0].name = "   ".into();
    assert!(matches!(
        store.save(&blank_name),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut long_prompt = saved.clone();
    long_prompt.profiles[0].guardrails = "x".repeat(MAX_PROMPT_CHARS + 1);
    assert!(matches!(
        store.save(&long_prompt),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut long_model = saved.clone();
    long_model.profiles[0].model = Some("m".repeat(201));
    assert!(matches!(
        store.save(&long_model),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut spaced_model = saved;
    spaced_model.profiles[0].model = Some("two words".into());
    assert!(matches!(
        store.save(&spaced_model),
        Err(CoreError::InvalidProfiles(_))
    ));
}

#[test]
fn profiles_ids_active_and_count_are_validated() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let base = store.load();

    let mut duplicate = base.clone();
    let office_id = duplicate.profiles[0].id.clone();
    duplicate.profiles[1].id = office_id;
    assert!(matches!(
        store.save(&duplicate),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut path_like = base.clone();
    path_like.profiles[0].id = "../office".into();
    assert!(matches!(
        store.save(&path_like),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut missing_active = base.clone();
    missing_active.active = "missing".into();
    assert!(matches!(
        store.save(&missing_active),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut no_profiles = base.clone();
    no_profiles.profiles.clear();
    no_profiles.active.clear();
    assert!(matches!(
        store.save(&no_profiles),
        Err(CoreError::InvalidProfiles(_))
    ));

    let mut many = base;
    many.profiles = (0..=MAX_PROFILES)
        .map(|index| Profile {
            id: format!("p-{index}"),
            name: format!("Profile {index}"),
            guardrails: String::new(),
            model: None,
            color: None,
        })
        .collect();
    many.active = "p-0".into();
    assert!(matches!(
        store.save(&many),
        Err(CoreError::InvalidProfiles(_))
    ));
}

#[test]
fn invalid_oversized_or_symlinked_file_gives_defaults() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    assert_eq!(store.load(), AiSettings::default());

    for contents in [
        "garbage".to_owned(),
        r#"{"version":2,"enabled":true,"provider":"openrouter","active":"office","profiles":[]}"#.to_owned(),
        r#"{"version":1,"enabled":true,"provider":"openrouter","active":"office","profiles":[],"extra":1}"#.to_owned(),
        r#"{"version":1,"enabled":true,"provider":"openrouter","active":"missing","profiles":[{"id":"office","name":"Office","guardrails":"","model":null}]}"#.to_owned(),
        r#"{"version":1,"enabled":true,"provider":"openrouter","active":"office","profiles":[{"id":"office","name":"Office","guardrails":"","model":null,"extra":true}]}"#.to_owned(),
    ] {
        fs::write(store.path(), contents).expect("write");
        assert_eq!(store.load(), AiSettings::default());
    }
    fs::write(store.path(), vec![b'x'; 1024 * 1024 + 1]).expect("oversize");
    assert_eq!(store.load(), AiSettings::default());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::remove_file(store.path()).expect("remove");
        let outside = tempfile::tempdir().expect("outside");
        let outside_file = outside.path().join("profiles.json");
        fs::write(
            &outside_file,
            r#"{"version":1,"enabled":true,"provider":"openrouter","active":"office","profiles":[{"id":"office","name":"Office","guardrails":"","model":null}]}"#,
        )
        .expect("outside profiles");
        symlink(&outside_file, store.path()).expect("symlink");
        assert_eq!(store.load(), AiSettings::default());
    }
}

#[test]
fn profile_crud_keeps_one_active_and_refuses_to_delete_the_last() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());

    let created = store
        .save_profile(None, "Friends", "Warm and brief", Some("model/a"), None)
        .expect("create");
    assert_eq!(created.profiles.len(), 4);
    let new_id = created.profiles[3].id.clone();
    assert_eq!(new_id, "profile-4");
    assert_eq!(created.active, "office");

    let updated = store
        .save_profile(Some(&new_id), "Close friends", "Warm", None, None)
        .expect("update");
    let profile = updated
        .profiles
        .iter()
        .find(|profile| profile.id == new_id)
        .expect("updated profile");
    assert_eq!(profile.name, "Close friends");
    assert_eq!(profile.guardrails, "Warm");
    assert_eq!(profile.model, None);

    let activated = store.set_active(&new_id).expect("activate");
    assert_eq!(activated.active, new_id);
    let deleted = store.delete_profile(&new_id).expect("delete active");
    assert_eq!(deleted.profiles.len(), 3);
    assert_eq!(deleted.active, "office", "another profile becomes active");
    assert!(matches!(
        store.delete_profile("missing"),
        Err(CoreError::InvalidProfiles(_))
    ));
    assert!(matches!(
        store.save_profile(Some("missing"), "X", "", None, None),
        Err(CoreError::InvalidProfiles(_))
    ));

    store.delete_profile("friendly").expect("delete friendly");
    store
        .delete_profile("vibe-coding")
        .expect("delete vibe coding");
    assert!(matches!(
        store.delete_profile("office"),
        Err(CoreError::InvalidProfiles(_))
    ));
    assert_eq!(store.load().profiles.len(), 1);
}

#[test]
fn creation_stops_at_twenty_profiles() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    while store.load().profiles.len() < MAX_PROFILES {
        store
            .save_profile(None, "Extra", "", None, None)
            .expect("create profile");
    }
    assert_eq!(store.load().profiles.len(), MAX_PROFILES);
    assert!(matches!(
        store.save_profile(None, "Too many", "", None, None),
        Err(CoreError::InvalidProfiles(_))
    ));
}

#[test]
fn toggles_persist_enabled_provider_and_active() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    assert!(!store.load().enabled);
    assert!(store.set_enabled(true).expect("enable").enabled);
    assert_eq!(
        store
            .set_provider(Provider::OpenCodeGo)
            .expect("provider")
            .provider,
        Provider::OpenCodeGo
    );
    assert_eq!(
        store.set_active("friendly").expect("active").active,
        "friendly"
    );
    assert!(matches!(
        store.set_active("missing"),
        Err(CoreError::InvalidProfiles(_))
    ));

    let reloaded = ProfileStore::new(root.path()).load();
    assert!(reloaded.enabled);
    assert_eq!(reloaded.provider, Provider::OpenCodeGo);
    assert_eq!(reloaded.active, "friendly");
}

#[test]
fn failed_save_leaves_the_previous_file_intact() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let saved = store.set_enabled(true).expect("save");
    let before = fs::read(store.path()).expect("file");
    let mut invalid = saved;
    invalid.profiles[0].name = String::new();
    assert!(matches!(
        store.save(&invalid),
        Err(CoreError::InvalidProfiles(_))
    ));
    assert_eq!(fs::read(store.path()).expect("file"), before);
    assert!(store.load().enabled);
}

#[test]
fn display_colour_falls_back_to_the_palette_by_index() {
    assert_eq!(PALETTE.len(), 8);
    let defaults = AiSettings::default();
    assert_eq!(defaults.profiles[0].color.as_deref(), Some("#6a48ff"));
    assert_eq!(defaults.profiles[1].color.as_deref(), Some("#53e0a4"));
    let plain = Profile {
        id: "p".into(),
        name: "P".into(),
        guardrails: String::new(),
        model: None,
        color: None,
    };
    assert_eq!(plain.display_color(0), PALETTE[0]);
    assert_eq!(plain.display_color(3), PALETTE[3]);
    assert_eq!(plain.display_color(9), PALETTE[1]);
    let coloured = Profile {
        color: Some("#ff8a3d".into()),
        ..plain
    };
    assert_eq!(coloured.display_color(0), "#ff8a3d");
}

#[test]
fn colours_outside_the_palette_are_rejected() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    for bad in ["#123456", "red", "", "#6A48FF "] {
        let mut settings = store.load();
        settings.profiles[0].color = Some(bad.into());
        assert!(
            matches!(store.save(&settings), Err(CoreError::InvalidProfiles(_))),
            "{bad:?}"
        );
        assert!(matches!(
            store.save_profile(Some("office"), "Office", "", None, Some(bad)),
            Err(CoreError::InvalidProfiles(_))
        ));
    }
    let raw = r##"{"version":1,"enabled":true,"provider":"openrouter","active":"office","profiles":[{"id":"office","name":"Office","guardrails":"","model":null,"color":"#000000"}]}"##;
    fs::write(store.path(), raw).expect("write");
    assert_eq!(store.load(), AiSettings::default());
}

#[test]
fn an_old_file_without_colours_still_loads() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    fs::write(
        store.path(),
        r#"{"version":1,"enabled":true,"provider":"openrouter","active":"work","profiles":[{"id":"work","name":"Work","guardrails":"Short.","model":null},{"id":"home","name":"Home","guardrails":"","model":null}]}"#,
    )
    .expect("old file");
    let loaded = store.load();
    assert!(loaded.enabled);
    assert_eq!(loaded.active, "work");
    assert_eq!(
        loaded.profiles.len(),
        3,
        "a version-1 file gets the Vibe coding preset"
    );
    assert!(loaded.profiles[..2]
        .iter()
        .all(|profile| profile.color.is_none()));
    assert_eq!(loaded.profiles[1].display_color(1), PALETTE[1]);
}

#[test]
fn save_profile_keeps_picks_and_assigns_colours() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());

    let created = store
        .save_profile(None, "Family", "", None, None)
        .expect("create");
    assert_eq!(
        created.profiles[2].color.as_deref(),
        Some("#ffd23f"),
        "first colour no other profile uses"
    );

    let picked = store
        .save_profile(Some("office"), "Office", "", None, Some("#4cc3ff"))
        .expect("pick");
    assert_eq!(picked.profiles[0].color.as_deref(), Some("#4cc3ff"));
    let kept = store
        .save_profile(Some("office"), "Work", "", None, None)
        .expect("rename keeps colour");
    assert_eq!(kept.profiles[0].color.as_deref(), Some("#4cc3ff"));
    assert_eq!(store.load().profiles[0].color.as_deref(), Some("#4cc3ff"));

    let shared = store
        .save_profile(Some("friendly"), "Friendly", "", None, Some("#4cc3ff"))
        .expect("a used colour is allowed");
    assert_eq!(shared.profiles[1].color.as_deref(), Some("#4cc3ff"));

    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(store.path()).expect("profiles.json")).expect("json");
    assert_eq!(raw["profiles"][0]["color"], "#4cc3ff");
}

const OLD_FILE: &str = r#"{"version":1,"enabled":true,"provider":"openrouter","active":"work","profiles":[{"id":"work","name":"Work","guardrails":"Short.","model":null},{"id":"home","name":"Home","guardrails":"","model":null}]}"#;

#[test]
fn version_one_files_get_the_vibe_coding_preset_once() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    fs::write(store.path(), OLD_FILE).expect("old file");
    let loaded = store.load();
    let ids: Vec<&str> = loaded.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["work", "home", "vibe-coding"]);
    assert_eq!(loaded.profiles[2].name, "Vibe coding");
    assert_eq!(loaded.active, "work", "the active profile does not change");

    let saved = store.save(&loaded).expect("save");
    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(store.path()).expect("profiles.json")).expect("json");
    assert_eq!(raw["version"], 2);
    assert_eq!(store.load(), saved);

    let deleted = store.delete_profile("vibe-coding").expect("delete preset");
    assert!(deleted.profiles.iter().all(|p| p.id != "vibe-coding"));
    assert_eq!(store.load(), deleted, "a deleted preset stays deleted");
}

#[test]
fn a_full_version_one_file_gets_no_extra_profile() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    let profiles: Vec<serde_json::Value> = (0..MAX_PROFILES)
        .map(|index| serde_json::json!({"id": format!("p{index}"), "name": format!("P{index}"), "guardrails": "", "model": null}))
        .collect();
    let file = serde_json::json!({"version":1,"enabled":false,"provider":"openrouter","active":"p0","profiles":profiles});
    fs::write(store.path(), file.to_string()).expect("full file");
    let loaded = store.load();
    assert_eq!(loaded.profiles.len(), MAX_PROFILES);
    assert!(loaded.profiles.iter().all(|p| p.id != "vibe-coding"));
}

#[test]
fn a_version_one_file_that_already_has_the_preset_id_keeps_its_own() {
    let root = tempfile::tempdir().expect("root");
    let store = ProfileStore::new(root.path());
    fs::write(
        store.path(),
        r#"{"version":1,"enabled":false,"provider":"openrouter","active":"vibe-coding","profiles":[{"id":"vibe-coding","name":"Mine","guardrails":"x","model":null}]}"#,
    )
    .expect("file");
    let loaded = store.load();
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].name, "Mine");
}
