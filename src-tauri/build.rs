/// Goals to start with, one title per line. The file is optional and not in git.
const FIRST_GOALS: &str = "first-goals.txt";

fn main() {
    println!("cargo:rerun-if-changed={FIRST_GOALS}");
    if let Ok(goals) = std::fs::read_to_string(FIRST_GOALS) {
        // A variable can only hold one line.
        let titles: Vec<&str> = goals.lines().collect();
        println!("cargo:rustc-env=LOGBOOK_FIRST_GOALS={}", titles.join("\t"));
    }
    tauri_build::build()
}
