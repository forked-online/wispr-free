use serde::{Deserialize, Serialize};
use tauri::AppHandle;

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
}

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
}

#[tauri::command]
pub async fn system_status(app: AppHandle) -> ApiResult<SystemStatus> {
    platform::system_status(&app).await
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

/// For downloads: Android may freeze the app once the screen goes off.
#[tauri::command]
pub async fn keep_screen_on(app: AppHandle, on: bool) -> ApiResult<()> {
    platform::keep_screen_on(&app, on).await
}

#[cfg(target_os = "android")]
pub use platform::init;

#[cfg(target_os = "android")]
mod platform {
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{AppHandle, Manager, Wry};

    use super::{Microphone, SettingsTarget, SystemStatus};
    use crate::error::{ApiError, ApiResult, ErrorKind};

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

    pub async fn keep_screen_on(app: &AppHandle, on: bool) -> ApiResult<()> {
        call(app, "keepScreenOn", json!({ "on": on })).await
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use tauri::AppHandle;

    use super::{Microphone, Platform, SettingsTarget, SystemStatus};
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

    /// Desktop downloads go on with the screen off, so there is nothing to do.
    pub async fn keep_screen_on(_app: &AppHandle, _on: bool) -> ApiResult<()> {
        Ok(())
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
        assert_eq!(
            serde_json::to_value(status).expect("serialize status"),
            fixture
        );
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
    }

    #[test]
    fn desktop_status_has_no_phone_values() {
        assert_eq!(
            json!(platform::desktop_status()),
            json!({
                "platform": "desktop", "accessibilityEnabled": false, "microphone": "notAsked",
                "batteryUnrestricted": true, "vendor": "", "androidVersion": 0, "freeBytes": null,
            })
        );
    }

    #[test]
    fn phone_only_actions_are_unsupported_on_desktop() {
        let error = platform::unsupported();
        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert_eq!(json!(error)["kind"], "unsupported");
    }
}
