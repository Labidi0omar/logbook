//! Every default number and pattern in one place.

use std::time::Duration;

/// Commits closer together than this belong to the same inferred session.
pub const SESSION_GAP_MINUTES: u32 = 90;
/// Added to an inferred session, for the work done before its first commit.
pub const SESSION_LEAD_IN_MINUTES: u32 = 30;
/// A "day" ends at this local hour, so late-night work counts for the day before.
pub const DAY_CUTOFF_HOUR: u32 = 4;
/// A day with this much time started by hand counts for the streak, even without a commit.
pub const STREAK_TIMED_MINUTES: i64 = 20;
/// Shorter sessions started by hand were most likely a misclick and are dropped.
pub const SHORTEST_TIMED_SECONDS: i64 = 60;
/// A running session that Logbook hasn't seen for this long (the computer slept,
/// or Logbook was killed) ended when it was last seen.
pub const TIMER_SILENCE_SECONDS: i64 = 15 * 60;
/// The longest a line on a left-off card can be, in characters.
pub const CARD_LINE_LENGTH: usize = 300;
pub const ACTIVE_PROJECT_LIMIT: u32 = 2;
/// The longest reason for freezing a project, in characters.
pub const FREEZE_REASON_LENGTH: usize = 200;
/// Commits whose message matches one of these are treated as automated.
pub const IGNORE_PATTERNS: [&str; 3] = ["^Merge", r"^chore\(deps\)", "^bump"];

// Allowed ranges, inclusive.
pub const SESSION_GAP_RANGE: (u32, u32) = (10, 480);
pub const SESSION_LEAD_IN_RANGE: (u32, u32) = (0, 120);
pub const DAY_CUTOFF_RANGE: (u32, u32) = (0, 12);
pub const ACTIVE_PROJECT_RANGE: (u32, u32) = (1, 3);

pub const DATABASE_FILE: &str = "logbook.db";
/// Set this environment variable to keep data somewhere else (used in development).
pub const DATA_DIR_ENV: &str = "LOGBOOK_DATA_DIR";

/// How many of a session's commits a card looks at.
pub const CARD_MAX_COMMITS: u32 = 30;
/// How much of a diff an AI gets, in characters.
pub const DIFF_LENGTH: usize = 12_000;
/// Larger files are only named, not compared.
pub const DIFF_MAX_FILE_BYTES: i64 = 1_000_000;

/// How long an AI may work on one card.
pub const AI_TIMEOUT: Duration = Duration::from_secs(120);
pub const AI_MAX_OUTPUT_BYTES: u64 = 4_000_000;
/// How many failed calls are kept with their output, and how much of it.
pub const AI_LOG_ENTRIES: u32 = 20;
pub const AI_LOG_LENGTH: usize = 20_000;
/// An empty folder inside the data folder, for test calls.
pub const AI_TEST_FOLDER: &str = "ai-test";

/// Show or hide the window, and "I'm stuck". They work in every program.
pub const WINDOW_HOTKEY: &str = "Ctrl+Shift+L";
pub const STUCK_HOTKEY: &str = "Ctrl+Shift+K";
/// Where prompts for an agent in a terminal are kept, inside the data folder.
pub const STUCK_FOLDER: &str = "stuck";
pub const STUCK_KEEP_SECONDS: u64 = 7 * 24 * 60 * 60;
/// The longest question, in characters.
pub const STUCK_LENGTH: usize = 50_000;
pub const STUCK_COMMITS: u32 = 5;
pub const STUCK_COMMIT_LENGTH: usize = 500;
/// Asking again about the same project within this time counts as once.
pub const STUCK_AGAIN_SECONDS: i64 = 10 * 60;

/// The longest goal title or checklist item, in characters.
pub const GOAL_TEXT_LENGTH: usize = 200;
/// From `first-goals.txt` at build time, see `build.rs`.
pub const FIRST_GOALS: Option<&str> = option_env!("LOGBOOK_FIRST_GOALS");

/// Where copies of inbox files are kept, inside the data folder.
pub const INBOX_FOLDER: &str = "inbox";
pub const INBOX_MAX_FILE_BYTES: u64 = 100_000_000;
/// In characters.
pub const INBOX_NAME_LENGTH: usize = 200;
pub const INBOX_TEXT_LENGTH: usize = 20_000;
/// What the window can show. Other files only get their name.
pub const INBOX_IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "avif"];
/// How many items a list shows at most.
pub const INBOX_SHOWN: u32 = 200;
/// How often the watched folder is checked.
pub const INBOX_INTERVAL: Duration = Duration::from_secs(5);
/// Files in the watched folder that end like this are never added: unfinished
/// downloads, and files the system puts in every folder.
pub const INBOX_SKIPPED: [&str; 6] = [
    ".tmp",
    ".part",
    ".partial",
    ".crdownload",
    "desktop.ini",
    "thumbs.db",
];
/// How many results a search shows of each kind.
pub const SEARCH_SHOWN: u32 = 20;

pub const BACKUP_FOLDER: &str = "backups";
pub const BACKUP_PREFIX: &str = "logbook-";
pub const BACKUPS_KEPT: usize = 7;
/// How often to check whether today's backup is there.
pub const BACKUP_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// What an import replaced, in the same folder.
pub const BEFORE_IMPORT_PREFIX: &str = "before-import-";
pub const BEFORE_IMPORT_KEPT: usize = 3;
/// More text than this isn't a Logbook export.
pub const IMPORT_MAX_BYTES: u64 = 1_000_000_000;

/// Passed when the system starts Logbook: it goes straight to the tray.
pub const HIDDEN_ARG: &str = "--hidden";

/// How often every repo is checked, in case a file-system event was missed.
pub const SCAN_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How often a running session is saved and shown.
pub const TIMER_INTERVAL: Duration = Duration::from_secs(60);
/// How often a repo's branches are checked for a change.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(3);
/// How long after the first change in a repo it is read again.
pub const WATCH_DELAY: Duration = Duration::from_secs(10);
/// How deep to look for repos inside a folder the user picked.
pub const REPO_SEARCH_DEPTH: usize = 2;
/// Smaller batches aren't worth starting another thread for.
pub const MIN_COMMITS_PER_THREAD: usize = 100;
/// How many weeks the heatmap shows, the current one included.
pub const HEATMAP_WEEKS: u64 = 26;
/// Given to new projects in turn.
pub const PROJECT_COLORS: [&str; 8] = [
    "#4f8fd0", "#d0764f", "#4fa58a", "#b06fc4", "#c79a3b", "#d0607f", "#6f7bd6", "#7d9a4a",
];
