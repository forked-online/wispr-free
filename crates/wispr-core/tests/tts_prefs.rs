use std::fs;
use wispr_core::tts_prefs::{TtsSettings, TtsSettingsStore};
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
