use tauri::Manager;

#[tauri::command]
fn core_version() -> String {
    wispr_core::VERSION.to_owned()
}

mod error;
mod models;
mod system;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(system::init());
    let result = builder
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            // Kotlin's EngineHolder.kt uses File(context.dataDir, "speech") for the same store.
            app.manage(models::ModelsState::new(app_data_dir.join("speech"))?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            core_version,
            models::list_models,
            models::download_model,
            models::cancel_download,
            models::activate_model,
            models::delete_model,
            models::storage_used,
            system::system_status,
            system::request_microphone,
            system::open_settings,
            system::keep_screen_on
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
