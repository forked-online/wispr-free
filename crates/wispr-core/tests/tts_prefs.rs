use std::fs;
use wispr_core::tts_prefs::{
    TtsSettings, TtsSettingsPatch, TtsSettingsStore, MAX_SPEED, MIN_SPEED,
};
use wispr_core::CoreError;

#[test]
fn missing_or_corrupt_file_returns_defaults() {
    let root = tempfile::tempdir().expect("tempdir");
    let store = TtsSettingsStore::new(root.path());
    let defaults = store.load();
    assert_eq!(defaults, TtsSettings::default());
    assert!((defaults.speed - 1.0).abs() < f32::EPSILON);
    assert!(defaults.clean_markdown);
    assert!(defaults.speakers.is_empty());

    fs::write(store.path(), "{not json").expect("corrupt");
    assert_eq!(store.load(), TtsSettings::default());

    fs::write(
        store.path(),
        r#"{"version":2,"speed":1.5,"clean_markdown":true,"speakers":{}}"#,
    )
    .expect("future version");
    assert_eq!(store.load(), TtsSettings::default());
}

#[test]
fn round_trips_speed_clean_toggle_and_per_model_speakers() {
    let root = tempfile::tempdir().expect("tempdir");
    let store = TtsSettingsStore::new(root.path());
    let mut settings = TtsSettings {
        speed: 1.5,
        clean_markdown: false,
        speakers: Default::default(),
    };
    settings
        .set_speaker("supertonic-tts-int8", 3)
        .expect("valid speaker");
    store.save(&settings).expect("save");

    let loaded = store.load();
    assert_eq!(loaded, settings);
    assert_eq!(loaded.speaker_for("supertonic-tts-int8"), 3);
    assert_eq!(loaded.speaker_for("kokoro-int8-en-v1-0"), 0);
}

#[test]
fn load_clamps_a_finite_out_of_range_speed_and_keeps_the_other_settings() {
    let root = tempfile::tempdir().expect("tempdir");
    let store = TtsSettingsStore::new(root.path());
    let write = |speed: &str, speakers: &str| {
        fs::write(
            store.path(),
            format!(
                r#"{{"version":1,"speed":{speed},"clean_markdown":false,"speakers":{speakers}}}"#
            ),
        )
        .expect("write settings");
    };
    for (saved, expected) in [("3.0", MAX_SPEED), ("0.1", MIN_SPEED), ("-1", MIN_SPEED)] {
        write(saved, r#"{"supertonic-tts-int8":3}"#);
        let loaded = store.load();
        assert!((loaded.speed - expected).abs() < f32::EPSILON, "{saved}");
        assert!(!loaded.clean_markdown);
        assert_eq!(loaded.speaker_for("supertonic-tts-int8"), 3);
    }
    // Not finite as f32, or invalid speakers: still the defaults.
    for (speed, speakers) in [
        ("1e39", r#"{"supertonic-tts-int8":3}"#),
        ("3.0", r#"{"supertonic-tts-int8":-1}"#),
        ("3.0", r#"{"../escape":0}"#),
    ] {
        write(speed, speakers);
        assert_eq!(store.load(), TtsSettings::default(), "{speed} {speakers}");
    }
}

#[test]
fn rejects_out_of_range_speed_negative_speaker_and_bad_model_id() {
    let root = tempfile::tempdir().expect("tempdir");
    let store = TtsSettingsStore::new(root.path());
    for bad_speed in [0.0, 0.4, 2.6, f32::NAN, f32::INFINITY] {
        let bad = TtsSettings {
            speed: bad_speed,
            ..TtsSettings::default()
        };
        assert!(matches!(
            store.save(&bad),
            Err(CoreError::InvalidTtsSettings(_))
        ));
    }

    let mut bad_sid = TtsSettings::default();
    bad_sid.speakers.insert("supertonic-tts-int8".into(), -1);
    assert!(matches!(
        store.save(&bad_sid),
        Err(CoreError::InvalidTtsSettings(_))
    ));

    let mut bad_id = TtsSettings::default();
    bad_id.speakers.insert("../escape".into(), 0);
    assert!(matches!(
        store.save(&bad_id),
        Err(CoreError::InvalidTtsSettings(_))
    ));
}

fn speaker(model_id: &str, speaker: i32) -> TtsSettingsPatch {
    TtsSettingsPatch {
        speaker: Some((model_id.into(), speaker)),
        ..Default::default()
    }
}

#[test]
fn an_update_changes_only_what_it_names_and_returns_the_result() {
    let root = tempfile::tempdir().expect("tempdir");
    let store = TtsSettingsStore::new(root.path());
    store.update(&speaker("a", 3)).expect("speaker");
    let speed = TtsSettingsPatch {
        speed: Some(1.5),
        ..Default::default()
    };
    store.update(&speed).expect("speed");
    let raw = TtsSettingsPatch {
        clean_markdown: Some(false),
        ..Default::default()
    };
    let result = store.update(&raw).expect("raw");
    assert_eq!(
        result,
        TtsSettings {
            speed: 1.5,
            clean_markdown: false,
            speakers: [("a".to_owned(), 3)].into(),
        }
    );
    assert_eq!(store.load(), result);

    let bad_speed = TtsSettingsPatch {
        speed: Some(9.0),
        ..Default::default()
    };
    for bad in [bad_speed, speaker("a", -1), speaker("../a", 0)] {
        assert!(matches!(
            store.update(&bad),
            Err(CoreError::InvalidTtsSettings(_))
        ));
    }
    assert_eq!(store.load(), result);
}

/// Each thread opens the files anew, as the app, `:dictation` and `:tts` do.
#[test]
fn updates_at_the_same_time_never_lose_one_another() {
    let root = tempfile::tempdir().expect("tempdir");
    for round in 0..20 {
        std::thread::scope(|scope| {
            for writer in 0..4 {
                let root = root.path();
                scope.spawn(move || {
                    TtsSettingsStore::new(root)
                        .update(&speaker(&format!("voice-{writer}"), round))
                        .expect("speaker");
                });
            }
            scope.spawn(|| {
                let speed = if round % 2 == 0 { 1.5 } else { 2.0 };
                TtsSettingsStore::new(root.path())
                    .update(&TtsSettingsPatch {
                        speed: Some(speed),
                        ..Default::default()
                    })
                    .expect("speed");
            });
        });
        let saved = TtsSettingsStore::new(root.path()).load();
        assert_eq!(saved.speed, if round % 2 == 0 { 1.5 } else { 2.0 });
        for writer in 0..4 {
            assert_eq!(saved.speaker_for(&format!("voice-{writer}")), round);
        }
    }
}

#[test]
fn an_update_waits_for_the_lock_of_another_process() {
    let root = tempfile::tempdir().expect("tempdir");
    let lock = fs::File::create(root.path().join("tts-settings.lock")).expect("lock file");
    lock.lock().expect("lock");
    let (done, waiting) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let root = root.path();
        scope.spawn(move || {
            let result = TtsSettingsStore::new(root).update(&speaker("a", 3));
            done.send(result.is_ok()).expect("send");
        });
        assert!(waiting
            .recv_timeout(std::time::Duration::from_millis(200))
            .is_err());
        lock.unlock().expect("unlock");
        assert_eq!(waiting.recv(), Ok(true));
    });
}
