#[tauri::command]
fn core_version() -> String {
    wispr_core::VERSION.to_owned()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![core_version])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        // The Android entry point drops return values, but its stderr goes to logcat
        // (tag RustStdoutStderr).
        eprintln!("Failed to run Wispr Free: {error}");
        #[cfg(desktop)]
        std::process::exit(1);
    }
}
