use regex::Regex;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri_plugin_global_shortcut::Shortcut;
use ts_rs::TS;

use crate::ai::AiChoice;
use crate::config;
use crate::error::{AppError, Result};
use crate::open_agent::ClaudeIn;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    /// `None` means "follow the operating system".
    pub fn for_window(self) -> Option<tauri::Theme> {
        match self {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        }
    }
}

/// Each field is one row in the `settings` table, under the field's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Settings {
    pub theme: Theme,
    /// Extra author emails, on top of the ones in git config.
    pub author_emails: Vec<String>,
    pub day_cutoff_hour: u32,
    pub session_gap_minutes: u32,
    pub session_lead_in_minutes: u32,
    pub active_project_limit: u32,
    /// Show the sessions that Claude Code keeps on this computer.
    pub read_chats: bool,
    /// The time Claude Code worked on a project counts as work time.
    pub count_chats: bool,
    pub ignore_patterns: Vec<String>,
    /// New files in this folder are added to the inbox. Empty: off.
    pub inbox_folder: String,
    /// Like `Ctrl+Shift+L`. Empty: off.
    pub window_hotkey: String,
    pub stuck_hotkey: String,
    pub ai_choice: AiChoice,
    /// Where Logbook opens Claude Code for the user.
    pub claude_in: ClaudeIn,
    /// Empty: the provider's own default.
    pub claude_model: String,
    pub codex_model: String,
    /// Without the `/chat/completions` at the end. The key is in the keychain.
    pub api_base_url: String,
    pub api_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            author_emails: Vec::new(),
            day_cutoff_hour: config::DAY_CUTOFF_HOUR,
            session_gap_minutes: config::SESSION_GAP_MINUTES,
            session_lead_in_minutes: config::SESSION_LEAD_IN_MINUTES,
            active_project_limit: config::ACTIVE_PROJECT_LIMIT,
            read_chats: true,
            count_chats: true,
            ignore_patterns: config::IGNORE_PATTERNS.map(String::from).to_vec(),
            inbox_folder: String::new(),
            window_hotkey: config::WINDOW_HOTKEY.into(),
            stuck_hotkey: config::STUCK_HOTKEY.into(),
            ai_choice: AiChoice::ClaudeThenCodex,
            claude_in: ClaudeIn::App,
            claude_model: String::new(),
            codex_model: String::new(),
            api_base_url: String::new(),
            api_model: String::new(),
        }
    }
}

impl Settings {
    /// Reads stored values over the defaults. A value this version can't use
    /// (hand-edited, or from another version) falls back to its default alone.
    pub fn load(connection: &Connection) -> Result<Self> {
        let mut settings = Self::default();
        let mut statement = connection.prepare("SELECT key, value FROM settings")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (key, value) = row?;
            let Ok(value) = serde_json::from_str(&value) else {
                continue;
            };
            let mut fields = settings.to_map()?;
            fields.insert(key, value);
            if let Some(valid) = serde_json::from_value::<Self>(Value::Object(fields))
                .ok()
                .and_then(|candidate| candidate.validated().ok())
            {
                settings = valid;
            }
        }
        Ok(settings)
    }

    /// Checks and stores the settings, and returns them as stored.
    pub fn save(self, connection: &mut Connection) -> Result<Self> {
        let settings = self.checked()?;
        let transaction = connection.transaction()?;
        for (key, value) in settings.to_map()? {
            transaction.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                (key, value.to_string()),
            )?;
        }
        transaction.commit()?;
        Ok(settings)
    }

    /// Everything that has to hold before saving.
    pub fn checked(self) -> Result<Self> {
        let settings = self.validated()?;
        // Not in `validated`: while loading, one hotkey would be compared with
        // the other's default.
        if !settings.window_hotkey.is_empty()
            && parse_hotkey(&settings.window_hotkey) == parse_hotkey(&settings.stuck_hotkey)
        {
            return Err(invalid(
                "stuck_hotkey",
                "Both hotkeys can't use the same keys.".into(),
            ));
        }
        Ok(settings)
    }

    fn to_map(&self) -> Result<Map<String, Value>> {
        match serde_json::to_value(self)? {
            Value::Object(map) => Ok(map),
            _ => Ok(Map::new()),
        }
    }

    fn validated(mut self) -> Result<Self> {
        self.author_emails = clean_lines(self.author_emails);
        self.ignore_patterns = clean_lines(self.ignore_patterns);

        in_range(
            "day_cutoff_hour",
            self.day_cutoff_hour,
            config::DAY_CUTOFF_RANGE,
        )?;
        in_range(
            "session_gap_minutes",
            self.session_gap_minutes,
            config::SESSION_GAP_RANGE,
        )?;
        in_range(
            "session_lead_in_minutes",
            self.session_lead_in_minutes,
            config::SESSION_LEAD_IN_RANGE,
        )?;
        in_range(
            "active_project_limit",
            self.active_project_limit,
            config::ACTIVE_PROJECT_RANGE,
        )?;

        // Git accepts almost anything as an email, so only catch clear typos.
        if let Some(bad) = self
            .author_emails
            .iter()
            .find(|email| !email.contains('@') || email.contains(char::is_whitespace))
        {
            return Err(invalid(
                "author_emails",
                format!("“{bad}” is not an email address."),
            ));
        }
        if let Some(bad) = self.ignore_patterns.iter().find(|p| Regex::new(p).is_err()) {
            return Err(invalid(
                "ignore_patterns",
                format!("“{bad}” is not a valid regular expression."),
            ));
        }

        for (field, keys) in [
            ("window_hotkey", &self.window_hotkey),
            ("stuck_hotkey", &self.stuck_hotkey),
        ] {
            if !keys.is_empty() && parse_hotkey(keys).is_none() {
                return Err(invalid(
                    field,
                    "Use two of Ctrl, Alt, Shift and Win with another key.".into(),
                ));
            }
        }

        // These become command-line arguments, so nothing that looks like a flag.
        for (field, model) in [
            ("claude_model", &mut self.claude_model),
            ("codex_model", &mut self.codex_model),
            ("api_model", &mut self.api_model),
        ] {
            *model = model.trim().to_owned();
            let mut letters = model.chars();
            let starts_well = letters.next().is_none_or(char::is_alphanumeric);
            if !starts_well || !letters.all(|c| c.is_alphanumeric() || "-_.:/@[]".contains(c)) {
                return Err(invalid(field, format!("“{model}” is not a model name.")));
            }
        }
        let url = self.api_base_url.trim().trim_end_matches('/');
        let url = url.trim_end_matches("/chat/completions").to_owned();
        let is_url = reqwest::Url::parse(&url)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
        if !url.is_empty() && !is_url {
            return Err(invalid(
                "api_base_url",
                "Use an address like https://example.com/v1.".into(),
            ));
        }
        self.api_base_url = url;
        Ok(self)
    }
}

/// Two modifiers, because with one it could take Ctrl+C away from every program.
fn parse_hotkey(keys: &str) -> Option<Shortcut> {
    let hotkey: Shortcut = keys.parse().ok()?;
    (hotkey.mods.iter().count() >= 2).then_some(hotkey)
}

/// Trims every line and drops blanks and repeats, keeping the order.
fn clean_lines(lines: Vec<String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::with_capacity(lines.len());
    for line in lines {
        let line = line.trim();
        if !line.is_empty() && !clean.iter().any(|seen| seen == line) {
            clean.push(line.to_owned());
        }
    }
    clean
}

fn in_range(field: &'static str, value: u32, (min, max): (u32, u32)) -> Result<()> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(invalid(field, format!("Use a number from {min} to {max}.")))
    }
}

fn invalid(field: &'static str, message: String) -> AppError {
    AppError::InvalidSetting { field, message }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn with_db(test: impl FnOnce(&mut Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|connection| {
                test(connection);
                Ok(())
            })
            .unwrap();
    }

    fn rejected_field(settings: Settings) -> &'static str {
        match settings.validated() {
            Err(AppError::InvalidSetting { field, .. }) => field,
            other => panic!("expected a rejected setting, got {other:?}"),
        }
    }

    #[test]
    fn a_fresh_database_gives_the_defaults() {
        with_db(|db| assert_eq!(Settings::load(db).unwrap(), Settings::default()));
    }

    #[test]
    fn saved_settings_come_back_cleaned() {
        with_db(|db| {
            let saved = Settings {
                theme: Theme::Dark,
                day_cutoff_hour: 0,
                author_emails: vec![
                    " me@example.com ".into(),
                    "".into(),
                    "me@example.com".into(),
                ],
                ignore_patterns: vec![],
                ..Settings::default()
            }
            .save(db)
            .unwrap();
            assert_eq!(saved.author_emails, ["me@example.com"]);
            assert_eq!(Settings::load(db).unwrap(), saved);
        });
    }

    #[test]
    fn one_unusable_row_does_not_lose_the_others() {
        with_db(|db| {
            db.execute_batch(
                "INSERT INTO settings VALUES ('theme', '\"dark\"'), ('day_cutoff_hour', '99'),
                 ('session_gap_minutes', 'not json'), ('from_the_future', '1'),
                 ('active_project_limit', '3');",
            )
            .unwrap();
            let expected = Settings {
                theme: Theme::Dark,
                active_project_limit: 3,
                ..Settings::default()
            };
            assert_eq!(Settings::load(db).unwrap(), expected);
        });
    }

    #[test]
    fn ai_settings_are_cleaned_and_checked() {
        let defaults = Settings::default;
        let good = Settings {
            claude_model: " claude-opus-5-5[1m] ".into(),
            api_base_url: "http://localhost:11434/v1/chat/completions/".into(),
            ..defaults()
        };
        let good = good.validated().unwrap();
        assert_eq!(good.claude_model, "claude-opus-5-5[1m]");
        assert_eq!(good.api_base_url, "http://localhost:11434/v1");
        for model in ["--dangerously-skip-permissions", "a b", "a&b", "a\"b"] {
            let settings = Settings {
                codex_model: model.into(),
                ..defaults()
            };
            assert_eq!(rejected_field(settings), "codex_model");
        }
        for url in ["example.com", "file:///etc", "https://"] {
            let settings = Settings {
                api_base_url: url.into(),
                ..defaults()
            };
            assert_eq!(rejected_field(settings), "api_base_url");
        }
    }

    #[test]
    fn hotkeys_need_two_modifiers_and_differ() {
        let with = |window: &str, stuck: &str| Settings {
            window_hotkey: window.into(),
            stuck_hotkey: stuck.into(),
            ..Settings::default()
        };
        for keys in ["", "Ctrl+Shift+K", "Alt+Super+F5", "Ctrl+Alt+ArrowUp"] {
            assert!(with(keys, "Ctrl+Alt+J").checked().is_ok(), "{keys}");
        }
        for keys in ["L", "Ctrl+C", "Shift+A", "Ctrl+Shift", "Ctrl+Shift+Nope"] {
            assert_eq!(rejected_field(with(keys, "")), "window_hotkey", "{keys}");
        }
        assert!(with("Ctrl+Shift+J", "Shift+Ctrl+j").checked().is_err());
        assert!(with("", "").checked().is_ok());
        // Swapping the defaults must survive being read one by one.
        with_db(|db| {
            let swapped = with("Ctrl+Shift+K", "Ctrl+Shift+L").save(db).unwrap();
            assert_eq!(Settings::load(db).unwrap(), swapped);
        });
    }

    #[test]
    fn rejected_settings_name_the_field_and_store_nothing() {
        let defaults = Settings::default;
        assert_eq!(
            rejected_field(Settings {
                active_project_limit: 4,
                ..defaults()
            }),
            "active_project_limit"
        );
        assert_eq!(
            rejected_field(Settings {
                author_emails: vec!["nope".into()],
                ..defaults()
            }),
            "author_emails"
        );
        with_db(|db| {
            let bad = Settings {
                ignore_patterns: vec!["(".into()],
                theme: Theme::Dark,
                ..defaults()
            };
            assert!(bad.save(db).is_err());
            assert_eq!(Settings::load(db).unwrap(), defaults());
        });
    }
}
