// No console window next to the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = logbook_lib::run() {
        eprintln!("Logbook couldn't start: {error}");
        std::process::exit(1);
    }
}
