#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = wispr_app_lib::run() {
        eprintln!("Failed to run Wispr Free: {error}");
        std::process::exit(1);
    }
}
