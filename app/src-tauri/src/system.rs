use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use wispr_core::manifest::ModelKind;
use wispr_core::rewrite::Provider;

use crate::error::ApiResult;

/// What the UI needs to know about the phone. On Android the values come from SystemPlugin.kt.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    platform: Platform,
    accessibility_enabled: bool,
    microphone: Microphone,
    battery_unrestricted: bool,
    /// Lowercase manufacturer; iQOO phones report "vivo". Empty on desktop.
    vendor: String,
    /// The SDK number, not the version people see. 0 on desktop.
    android_version: u32,
    /// Free space for models. `None` on desktop, where reading it would need a dependency.
    free_bytes: Option<u64>,
    /// From `/proc/meminfo`, filled in by Rust; `None` when it can't be read.
    #[serde(default)]
    ram_total_bytes: Option<u64>,
    #[serde(default)]
    ram_available_bytes: Option<u64>,
    /// RAM all of the app's processes use now. Only Android reports it.
    #[serde(default)]
    app_ram_bytes: Option<u64>,
}

impl SystemStatus {
    fn with_meminfo(self, meminfo: Option<&str>) -> Self {
        let read = |key| meminfo.and_then(|text| crate::models::meminfo_bytes(text, key));
        Self {
            ram_total_bytes: read("MemTotal"),
            ram_available_bytes: read("MemAvailable"),
            ..self
        }
    }
}

static MEMINFO_WARNED: std::sync::Once = std::sync::Once::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Platform {
    Android,
    Desktop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Microphone {
    Granted,
    /// Android can still show its dialog.
    NotAsked,
    /// Only the system settings can change it now.
    Denied,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsTarget {
    Accessibility,
    AppInfo,
    Battery,
    ModelSearch,
    VoiceSearch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AiKeyErrorKind {
    NoKey,
    BadKey,
    Offline,
    Timeout,
    Provider,
    Empty,
    TooLarge,
    Disabled,
    Failed,
}

/// Answer from `SystemPlugin.testKey`: either available model ids or a plain failure kind.
/// Never carries the API key.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiKeyTestResult {
    ok: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<AiKeyErrorKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
}

#[tauri::command]
pub async fn system_status(app: AppHandle) -> ApiResult<SystemStatus> {
    let meminfo = crate::models::read_meminfo()
        .inspect_err(|error| {
            // Polled every 3 s by the Models screen: say it once.
            MEMINFO_WARNED.call_once(|| eprintln!("Could not read /proc/meminfo: {error}"));
        })
        .ok();
    Ok(platform::system_status(&app)
        .await?
        .with_meminfo(meminfo.as_deref()))
}

/// Shows the system dialog and returns after the user has answered.
#[tauri::command]
pub async fn request_microphone(app: AppHandle) -> ApiResult<Microphone> {
    platform::request_microphone(&app).await
}

#[tauri::command]
pub async fn open_settings(app: AppHandle, target: SettingsTarget) -> ApiResult<()> {
    platform::open_settings(&app, target).await
}

/// Answer from `SystemPlugin.takeOpenTab`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android side answers
#[derive(Deserialize)]
struct OpenTab {
    #[serde(default)]
    tab: Option<ModelKind>,
}

/// The Models tab the app was opened for, as by the read-aloud player when there is no voice.
/// Answers once per launch.
#[tauri::command]
pub async fn take_open_tab(app: AppHandle) -> ApiResult<Option<ModelKind>> {
    platform::take_open_tab(&app).await
}

/// For downloads: Android may freeze the app once the screen goes off.
#[tauri::command]
pub async fn keep_screen_on(app: AppHandle, on: bool) -> ApiResult<()> {
    platform::keep_screen_on(&app, on).await
}

/// Seals the API key in Android Keystore via `KeyVault`; the key never returns to the WebView.
#[tauri::command]
pub async fn save_ai_key(app: AppHandle, key: String) -> ApiResult<()> {
    platform::save_ai_key(&app, key).await
}

#[tauri::command]
pub async fn has_ai_key(app: AppHandle) -> ApiResult<bool> {
    platform::has_ai_key(&app).await
}

#[tauri::command]
pub async fn clear_ai_key(app: AppHandle) -> ApiResult<()> {
    platform::clear_ai_key(&app).await
}

/// Calls UniFFI `list_models` with the stored key and returns either models or a plain error kind.
#[tauri::command]
pub async fn test_ai_key(app: AppHandle, provider: Provider) -> ApiResult<AiKeyTestResult> {
    platform::test_ai_key(&app, provider).await
}

#[cfg(target_os = "android")]
pub use platform::init;

#[cfg(target_os = "android")]
pub(crate) mod platform {
    use serde::de::DeserializeOwned;
    use serde::Deserialize;
    use serde_json::{json, Value};
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{AppHandle, Manager, Wry};
    use wispr_core::manifest::ModelKind;
    use wispr_core::rewrite::Provider;

    use super::{AiKeyTestResult, Microphone, OpenTab, SettingsTarget, SystemStatus};
    use crate::compare::{CompareRun, Played, TtsCompareRun};
    use crate::error::{ApiError, ApiResult, ErrorKind};
    use crate::preview::Started;

    #[derive(Deserialize)]
    struct HasKey {
        #[serde(rename = "hasKey")]
        has_key: bool,
    }

    struct SystemPlugin(PluginHandle<Wry>);

    pub fn init() -> TauriPlugin<Wry> {
        Builder::new("system")
            .setup(|app, api| {
                let handle =
                    api.register_android_plugin("online.forked.wisprfree", "SystemPlugin")?;
                app.manage(SystemPlugin(handle));
                Ok(())
            })
            .build()
    }

    /// Kotlin answers from the main thread. Awaiting leaves that thread free; the blocking
    /// `run_mobile_plugin` would hold a thread for as long as the user looks at a dialog.
    async fn call<T: DeserializeOwned>(
        app: &AppHandle,
        command: &str,
        args: Value,
    ) -> ApiResult<T> {
        app.state::<SystemPlugin>()
            .0
            .run_mobile_plugin_async(command, args)
            .await
            .map_err(|error| ApiError {
                kind: ErrorKind::Internal,
                message: error.to_string(),
            })
    }

    pub async fn system_status(app: &AppHandle) -> ApiResult<SystemStatus> {
        call(app, "systemStatus", json!({})).await
    }

    pub async fn request_microphone(app: &AppHandle) -> ApiResult<Microphone> {
        // Kotlin answers with the whole status, as it is after the dialog.
        let status: SystemStatus = call(app, "requestMicrophone", json!({})).await?;
        Ok(status.microphone)
    }

    pub async fn open_settings(app: &AppHandle, target: SettingsTarget) -> ApiResult<()> {
        call(app, "openSettings", json!({ "target": target })).await
    }

    pub async fn take_open_tab(app: &AppHandle) -> ApiResult<Option<ModelKind>> {
        let answer: OpenTab = call(app, "takeOpenTab", json!({})).await?;
        Ok(answer.tab)
    }

    pub async fn keep_screen_on(app: &AppHandle, on: bool) -> ApiResult<()> {
        call(app, "keepScreenOn", json!({ "on": on })).await
    }

    pub async fn save_ai_key(app: &AppHandle, key: String) -> ApiResult<()> {
        call(app, "saveKey", json!({ "key": key })).await
    }

    pub async fn has_ai_key(app: &AppHandle) -> ApiResult<bool> {
        let answer: HasKey = call(app, "hasKey", json!({})).await?;
        Ok(answer.has_key)
    }

    pub async fn clear_ai_key(app: &AppHandle) -> ApiResult<()> {
        call(app, "clearKey", json!({})).await
    }

    pub async fn test_ai_key(app: &AppHandle, provider: Provider) -> ApiResult<AiKeyTestResult> {
        call(app, "testKey", json!({ "provider": provider })).await
    }

    pub async fn compare_record(app: &AppHandle) -> ApiResult<()> {
        call(app, "compareRecord", json!({})).await
    }

    pub async fn compare_run(app: &AppHandle, ids: &[String]) -> ApiResult<CompareRun> {
        call(app, "compareRun", json!({ "ids": ids })).await
    }

    pub async fn compare_cancel(app: &AppHandle) -> ApiResult<()> {
        call(app, "compareCancel", json!({})).await
    }

    pub async fn tts_compare_run(
        app: &AppHandle,
        seq: u64,
        ids: &[String],
    ) -> ApiResult<TtsCompareRun> {
        call(app, "ttsCompareRun", json!({ "seq": seq, "ids": ids })).await
    }

    pub async fn tts_compare_play(app: &AppHandle, seq: u64, id: &str) -> ApiResult<bool> {
        let answer: Played = call(app, "ttsComparePlay", json!({ "seq": seq, "id": id })).await?;
        Ok(answer.played)
    }

    pub async fn tts_compare_stop(app: &AppHandle, seq: u64, keep: bool) -> ApiResult<()> {
        call(app, "ttsCompareStop", json!({ "seq": seq, "keep": keep })).await
    }

    pub async fn tts_compare_cancel(app: &AppHandle, seq: u64) -> ApiResult<()> {
        call(app, "ttsCompareCancel", json!({ "seq": seq })).await
    }

    pub async fn tts_preview_play(
        app: &AppHandle,
        seq: u64,
        model: &str,
        speaker: i32,
        speed: f32,
    ) -> ApiResult<bool> {
        let args = json!({ "seq": seq, "model": model, "speaker": speaker, "speed": speed });
        let answer: Started = call(app, "ttsPreviewPlay", args).await?;
        Ok(answer.started)
    }

    pub async fn tts_preview_wait(app: &AppHandle, seq: u64) -> ApiResult<()> {
        call(app, "ttsPreviewWait", json!({ "seq": seq })).await
    }

    pub async fn tts_preview_stop(app: &AppHandle, seq: u64) -> ApiResult<()> {
        call(app, "ttsPreviewStop", json!({ "seq": seq })).await
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) mod platform {
    use tauri::AppHandle;
    use wispr_core::manifest::ModelKind;
    use wispr_core::rewrite::Provider;

    use super::{AiKeyTestResult, Microphone, Platform, SettingsTarget, SystemStatus};
    use crate::compare::{CompareRun, TtsCompareRun};
    use crate::error::{ApiError, ApiResult, ErrorKind};

    pub fn desktop_status() -> SystemStatus {
        SystemStatus {
            platform: Platform::Desktop,
            accessibility_enabled: false,
            microphone: Microphone::NotAsked,
            battery_unrestricted: true,
            vendor: String::new(),
            android_version: 0,
            free_bytes: None,
            ram_total_bytes: None,
            ram_available_bytes: None,
            app_ram_bytes: None,
        }
    }

    pub fn unsupported() -> ApiError {
        ApiError {
            kind: ErrorKind::Unsupported,
            message: "this only works on Android".into(),
        }
    }

    pub async fn system_status(_app: &AppHandle) -> ApiResult<SystemStatus> {
        Ok(desktop_status())
    }

    pub async fn request_microphone(_app: &AppHandle) -> ApiResult<Microphone> {
        Err(unsupported())
    }

    pub async fn open_settings(_app: &AppHandle, _target: SettingsTarget) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn take_open_tab(_app: &AppHandle) -> ApiResult<Option<ModelKind>> {
        Ok(None)
    }

    /// Desktop downloads go on with the screen off, so there is nothing to do.
    pub async fn keep_screen_on(_app: &AppHandle, _on: bool) -> ApiResult<()> {
        Ok(())
    }

    pub fn desktop_has_key() -> bool {
        false
    }

    pub async fn save_ai_key(_app: &AppHandle, _key: String) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn has_ai_key(_app: &AppHandle) -> ApiResult<bool> {
        Ok(desktop_has_key())
    }

    pub async fn clear_ai_key(_app: &AppHandle) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn test_ai_key(_app: &AppHandle, _provider: Provider) -> ApiResult<AiKeyTestResult> {
        Err(unsupported())
    }

    pub async fn compare_record(_app: &AppHandle) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn compare_run(_app: &AppHandle, _ids: &[String]) -> ApiResult<CompareRun> {
        Err(unsupported())
    }

    pub async fn compare_cancel(_app: &AppHandle) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn tts_compare_run(
        _app: &AppHandle,
        _seq: u64,
        _ids: &[String],
    ) -> ApiResult<TtsCompareRun> {
        Err(unsupported())
    }

    pub async fn tts_compare_play(_app: &AppHandle, _seq: u64, _id: &str) -> ApiResult<bool> {
        Err(unsupported())
    }

    pub async fn tts_compare_stop(_app: &AppHandle, _seq: u64, _keep: bool) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn tts_compare_cancel(_app: &AppHandle, _seq: u64) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn tts_preview_play(
        _app: &AppHandle,
        _seq: u64,
        _model: &str,
        _speaker: i32,
        _speed: f32,
    ) -> ApiResult<bool> {
        Err(unsupported())
    }

    pub async fn tts_preview_wait(_app: &AppHandle, _seq: u64) -> ApiResult<()> {
        Err(unsupported())
    }

    pub async fn tts_preview_stop(_app: &AppHandle, _seq: u64) -> ApiResult<()> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use serde_json::{json, Value};

    #[test]
    fn android_status_round_trips_through_the_shared_json_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../fixtures/system-status.json"))
                .expect("valid fixture");
        let status: SystemStatus =
            serde_json::from_value(fixture.clone()).expect("the answer Kotlin sends");
        assert_eq!(status.microphone, Microphone::NotAsked);
        assert_eq!(status.free_bytes, Some(52_613_349_376));
        assert_eq!(status.app_ram_bytes, Some(312_475_648));
        // Kotlin leaves the RAM of the whole phone to Rust, which reads /proc/meminfo.
        let status = status.with_meminfo(Some("MemTotal: 2 kB\nMemAvailable: 1 kB\n"));
        let mut expected = fixture;
        expected["ramTotalBytes"] = json!(2048);
        expected["ramAvailableBytes"] = json!(1024);
        assert_eq!(
            serde_json::to_value(status).expect("serialize status"),
            expected
        );
    }

    #[test]
    fn unreadable_meminfo_leaves_ram_unknown() {
        let status = platform::desktop_status().with_meminfo(None);
        assert_eq!(status.ram_total_bytes, None);
        let status = platform::desktop_status().with_meminfo(Some("MemTotal: 2 kB\n"));
        assert_eq!(status.ram_total_bytes, Some(2048));
        assert_eq!(status.ram_available_bytes, None);
    }

    #[test]
    fn microphone_answers_use_the_names_kotlin_and_the_ui_know() {
        for (microphone, name) in [
            (Microphone::Granted, "granted"),
            (Microphone::NotAsked, "notAsked"),
            (Microphone::Denied, "denied"),
        ] {
            assert_eq!(json!(microphone), name);
        }
    }

    #[test]
    fn only_known_settings_targets_are_accepted() {
        for name in ["accessibility", "appInfo", "battery"] {
            let target: SettingsTarget = serde_json::from_value(json!(name)).expect("known target");
            assert_eq!(json!(target), name);
        }
        assert!(serde_json::from_value::<SettingsTarget>(json!("developer")).is_err());
        assert_eq!(
            serde_json::from_value::<SettingsTarget>(json!("modelSearch")).expect("known target"),
            SettingsTarget::ModelSearch
        );
        assert_eq!(
            json!(
                serde_json::from_value::<SettingsTarget>(json!("voiceSearch"))
                    .expect("known target")
            ),
            "voiceSearch"
        );
    }

    #[test]
    fn desktop_status_has_no_phone_values() {
        assert_eq!(
            json!(platform::desktop_status()),
            json!({
                "platform": "desktop", "accessibilityEnabled": false, "microphone": "notAsked",
                "batteryUnrestricted": true, "vendor": "", "androidVersion": 0, "freeBytes": null,
                "ramTotalBytes": null, "ramAvailableBytes": null, "appRamBytes": null,
            })
        );
    }

    #[test]
    fn phone_only_actions_are_unsupported_on_desktop() {
        let error = platform::unsupported();
        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert_eq!(json!(error)["kind"], "unsupported");
    }

    #[test]
    fn ai_key_test_round_trips_through_the_shared_json_fixture() {
        let fixture: Value = serde_json::from_str(include_str!("../../fixtures/ai-key-test.json"))
            .expect("valid fixture");
        let results: Vec<AiKeyTestResult> =
            serde_json::from_value(fixture.clone()).expect("the answers Kotlin sends");
        assert_eq!(results.len(), 2);
        assert!(results[0].ok);
        assert_eq!(
            results[0].models,
            vec![
                "openai/gpt-4o-mini".to_owned(),
                "anthropic/claude-3.5-haiku".to_owned(),
            ]
        );
        assert!(!results[1].ok);
        assert_eq!(results[1].error, Some(AiKeyErrorKind::Provider));
        assert_eq!(results[1].status, Some(429));
        assert_eq!(
            serde_json::to_value(results).expect("serialize key test results"),
            fixture
        );
    }

    #[test]
    fn ai_key_error_kinds_use_the_names_kotlin_and_the_ui_know() {
        for (kind, name) in [
            (AiKeyErrorKind::NoKey, "noKey"),
            (AiKeyErrorKind::BadKey, "badKey"),
            (AiKeyErrorKind::Offline, "offline"),
            (AiKeyErrorKind::Timeout, "timeout"),
            (AiKeyErrorKind::Provider, "provider"),
            (AiKeyErrorKind::Empty, "empty"),
            (AiKeyErrorKind::TooLarge, "tooLarge"),
            (AiKeyErrorKind::Disabled, "disabled"),
            (AiKeyErrorKind::Failed, "failed"),
        ] {
            let parsed: AiKeyErrorKind =
                serde_json::from_value(json!(name)).expect("known error kind");
            assert_eq!(parsed, kind);
            assert_eq!(json!(kind), name);
        }
        assert!(serde_json::from_value::<AiKeyErrorKind>(json!("other")).is_err());
    }

    #[test]
    fn open_tab_answers_use_the_names_kotlin_and_the_ui_know() {
        let tab = |answer: Value| {
            serde_json::from_value::<OpenTab>(answer).map(|answer| json!(answer.tab))
        };
        assert_eq!(tab(json!({ "tab": "tts" })).expect("voices"), "tts");
        assert_eq!(tab(json!({ "tab": null })).expect("none"), Value::Null);
        assert_eq!(tab(json!({})).expect("none"), Value::Null);
        assert!(tab(json!({ "tab": "settings" })).is_err());
    }

    #[test]
    fn desktop_has_no_saved_key() {
        assert!(!platform::desktop_has_key());
    }
}
