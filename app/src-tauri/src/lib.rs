use tauri::Manager;

mod compare;
mod error;
mod models;
mod preview;
mod profiles;
mod system;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(system::init());
    let result = builder
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let speech_root = app_data_dir.join("speech");
            // Kotlin's EngineHolder.kt uses File(context.dataDir, "speech") for the same store.
            app.manage(models::ModelsState::new(speech_root.clone())?);
            app.manage(profiles::ProfilesState::new(speech_root));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            models::list_models,
            models::download_model,
            models::cancel_download,
            models::activate_model,
            models::delete_model,
            models::storage_used,
            models::refresh_catalog,
            models::check_hf_model,
            models::tts_settings,
            models::update_tts_settings,
            models::tts_model_speakers,
            compare::compare_record,
            compare::compare_run,
            compare::compare_cancel,
            compare::tts_compare_run,
            compare::tts_compare_play,
            compare::tts_compare_stop,
            compare::tts_compare_cancel,
            preview::tts_preview_play,
            preview::tts_preview_wait,
            preview::tts_preview_stop,
            system::system_status,
            system::request_microphone,
            system::open_settings,
            system::take_open_tab,
            system::keep_screen_on,
            system::save_ai_key,
            system::has_ai_key,
            system::clear_ai_key,
            system::test_ai_key,
            profiles::ai_settings,
            profiles::save_profile,
            profiles::delete_profile,
            profiles::set_active_profile,
            profiles::set_ai_enabled,
            profiles::set_ai_provider
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        // The Android entry point drops return values, but its stderr goes to logcat
        // (tag RustStdoutStderr).
        eprintln!("Failed to run Wispr Free: {error}");
        #[cfg(desktop)]
        std::process::exit(1);
    }
}
