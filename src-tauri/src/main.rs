// No console window next to the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(agent_args) = logbook_lib::agent_args(&args) {
        // An AI started it. What goes wrong here must never stop the AI.
        if let Err(error) = logbook_lib::run_agent(agent_args) {
            eprintln!("Logbook: {error}");
        }
        return;
    }
    if let Err(error) = logbook_lib::run() {
        eprintln!("Logbook couldn't start: {error}");
        std::process::exit(1);
    }
}
