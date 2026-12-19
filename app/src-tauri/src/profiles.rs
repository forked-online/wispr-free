use std::path::PathBuf;
use tauri::State;
use wispr_core::profiles::{AiSettings, ProfileStore};
use wispr_core::rewrite::Provider;

use crate::error::ApiResult;
use crate::models::blocking;

/// Shares the speech root with `ModelsState`, so the UI and the dictation process read
/// the same `profiles.json`.
pub struct ProfilesState {
    root: PathBuf,
}

impl ProfilesState {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

#[tauri::command]
pub async fn ai_settings(state: State<'_, ProfilesState>) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || Ok(store.load())).await
}

/// Creates a profile when `id` is absent; updates the named profile otherwise. A missing
/// `color` keeps the saved one (or picks the first unused colour for a new profile).
#[tauri::command]
pub async fn save_profile(
    state: State<'_, ProfilesState>,
    id: Option<String>,
    name: String,
    guardrails: String,
    model: Option<String>,
    color: Option<String>,
) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || {
        store.save_profile(
            id.as_deref(),
            &name,
            &guardrails,
            model.as_deref(),
            color.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn delete_profile(state: State<'_, ProfilesState>, id: String) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || store.delete_profile(&id)).await
}

#[tauri::command]
pub async fn set_active_profile(
    state: State<'_, ProfilesState>,
    id: String,
) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || store.set_active(&id)).await
}

#[tauri::command]
pub async fn set_ai_enabled(
    state: State<'_, ProfilesState>,
    enabled: bool,
) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || store.set_enabled(enabled)).await
}

#[tauri::command]
pub async fn set_ai_provider(
    state: State<'_, ProfilesState>,
    provider: Provider,
) -> ApiResult<AiSettings> {
    let store = ProfileStore::new(&state.root);
    blocking(move || store.set_provider(provider)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_the_shared_json_fixture() {
        let actual = serde_json::to_value(AiSettings::default()).expect("serialize defaults");
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/ai-profiles.json"))
                .expect("valid fixture");
        assert_eq!(actual, expected);
    }

    #[test]
    fn providers_use_the_names_the_ui_sends() {
        for (name, provider) in [
            ("openrouter", Provider::OpenRouter),
            ("opencode-go", Provider::OpenCodeGo),
        ] {
            let parsed: Provider =
                serde_json::from_value(serde_json::json!(name)).expect("known provider");
            assert_eq!(parsed, provider);
            assert_eq!(serde_json::to_value(provider).expect("serialize"), name);
        }
        assert!(serde_json::from_value::<Provider>(serde_json::json!("other")).is_err());
    }

    #[test]
    fn state_root_is_the_shared_speech_directory() {
        let root = tempfile::tempdir().expect("root");
        let state = ProfilesState::new(root.path().to_path_buf());
        let store = ProfileStore::new(&state.root);
        let saved = store
            .save_profile(None, "Friends", "Warm", None, None)
            .expect("save profile");
        assert_eq!(saved.profiles.len(), 3);
        assert_eq!(store.load(), saved);
    }
}
