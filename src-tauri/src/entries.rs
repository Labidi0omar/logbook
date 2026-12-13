//! What was done: one entry per feature an AI worked on in a session, and the
//! user's own notes. `story.rs` puts them together for a project's page.

use std::path::Path;

use chrono::{Days, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cards::{self, clip};
use crate::config;
use crate::days::Calendar;
use crate::error::{AppError, Result};
use crate::inbox::{self, InboxItem};
use crate::plan::{self, PlanKind};

/// Whether the feature works now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum WorkState {
    Works,
    Untested,
    Unfinished,
    Broken,
}

impl WorkState {
    fn key(self) -> &'static str {
        match self {
            Self::Works => "works",
            Self::Untested => "untested",
            Self::Unfinished => "unfinished",
            Self::Broken => "broken",
        }
    }
}

/// The source of a feature that the user added.
pub const BY_HAND: &str = "user";

/// What an AI reports. It waits as a file until the app picks it up.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Logged {
    /// The linked repo, exactly as Logbook stores it.
    pub repo: String,
    pub session: String,
    pub source: String,
    pub feature: String,
    pub state: WorkState,
    /// What sort of thing it is, for the plan.
    #[serde(default)]
    pub kind: Option<PlanKind>,
    pub did: String,
    #[serde(default)]
    pub broken: String,
    #[serde(default)]
    pub next: String,
    /// When the work on it began, as far as known.
    pub since: i64,
    pub at: i64,
    /// The day it was done, if that isn't now. `since` and `at` are then
    /// worked out from what is known about that day.
    #[serde(default)]
    pub day: Option<NaiveDate>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct WorkEntry {
    pub id: i32,
    /// `me` for a note, `user` for a feature the user added, or which AI wrote it.
    pub source: String,
    pub feature: String,
    /// `null` for the user's own notes.
    pub state: Option<WorkState>,
    pub did: String,
    pub broken: String,
    pub next: String,
    pub note: String,
    #[ts(type = "number")]
    pub at: i64,
    pub items: Vec<InboxItem>,
}

/// Stores what an AI reported. Reporting the same feature again in the same
/// session and day replaces it, but never the user's note. Returns false if the
/// repo isn't linked to a project.
pub fn log<Tz: TimeZone>(
    connection: &mut Connection,
    calendar: &Calendar<Tz>,
    logged: &Logged,
) -> Result<bool> {
    let project: Option<i64> = connection
        .query_row(
            "SELECT project_id FROM repos WHERE path = ?1",
            [&logged.repo],
            |row| row.get(0),
        )
        .optional()?;
    let Some(project) = project else {
        return Ok(false);
    };
    match logged.day.filter(|day| *day <= calendar.day_of(logged.at)) {
        None => log_for(connection, calendar, project, logged)?,
        Some(day) => {
            let (since, at) = span(connection, calendar, project, &logged.session, day)?
                .unwrap_or((logged.since, logged.at));
            let past = Logged {
                since,
                at: at.min(logged.at),
                ..logged.clone()
            };
            log_for(connection, calendar, project, &past)?;
        }
    }
    if let Some(kind) = logged.kind {
        plan::suggest_kind(connection, project, &logged.feature, kind, logged.at)?;
    }
    Ok(true)
}

/// When work on an earlier day took place: during its session, or else between
/// its commits, or else around noon.
fn span<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    project: i64,
    session: &str,
    day: NaiveDate,
) -> Result<Option<(i64, i64)>> {
    let chat = connection
        .query_row(
            "SELECT started_at, ended_at FROM chats
             WHERE project_id = ?1 AND session = ?2 AND day = ?3",
            (project, session, day.to_string()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (Some(start), Some(end)) = (
        calendar.start_of(day),
        calendar.start_of(day + Days::new(1)),
    ) else {
        return Ok(chat);
    };
    if let Some((from, to)) = chat {
        // The last message can come just after the day ended.
        return Ok(Some((from, i64::min(to, end - 1))));
    }
    let commits: (Option<i64>, Option<i64>) = connection.query_row(
        "SELECT min(ts), max(ts) FROM commits JOIN repos ON repos.id = repo_id
         WHERE project_id = ?1 AND ts >= ?2 AND ts < ?3",
        (project, start, end),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let noon = start + (end - start) / 3;
    Ok(Some(match commits {
        (Some(from), Some(to)) => (from, to),
        _ => (noon, noon),
    }))
}

/// A feature the user adds by hand.
pub fn add_feature<Tz: TimeZone>(
    connection: &mut Connection,
    calendar: &Calendar<Tz>,
    project: i64,
    session: &str,
    name: &str,
    state: WorkState,
    at: i64,
) -> Result<()> {
    if name.trim().is_empty() {
        return Err(AppError::InvalidInput("Give the feature a name.".into()));
    }
    let logged = Logged {
        repo: String::new(),
        session: session.to_owned(),
        source: BY_HAND.into(),
        feature: name.to_owned(),
        state,
        kind: None,
        did: String::new(),
        broken: String::new(),
        next: String::new(),
        since: at,
        at,
        day: None,
    };
    log_for(connection, calendar, project, &logged)
}

/// Like `log`, for a project that is known.
pub fn log_for<Tz: TimeZone>(
    connection: &mut Connection,
    calendar: &Calendar<Tz>,
    project: i64,
    logged: &Logged,
) -> Result<()> {
    let transaction = connection.transaction()?;
    let feature = one_line(&logged.feature);
    let text = |text: &str| clip(text.trim(), config::ENTRY_TEXT_LENGTH);
    // A session can stay open for days. Each day gets its own entry.
    let day = calendar.day_of(logged.at);
    let today = calendar.start_of(day).unwrap_or(logged.at);
    let tomorrow = calendar.start_of(day + Days::new(1)).unwrap_or(i64::MAX);
    let known: Option<i64> = transaction
        .query_row(
            "SELECT id FROM work_entries
             WHERE project_id = ?1 AND session = ?2 AND source <> 'me' AND ended_at >= ?3
               AND ended_at < ?5 AND lower(feature) = lower(?4)
             ORDER BY ended_at DESC LIMIT 1",
            (project, &logged.session, today, &feature, tomorrow),
            |row| row.get(0),
        )
        .optional()?;
    let id = match known {
        Some(id) => id,
        None => {
            transaction.execute(
                "INSERT INTO work_entries
                     (project_id, source, session, feature, started_at, ended_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (
                    project,
                    &logged.source,
                    &logged.session,
                    &feature,
                    logged.since.max(today).min(logged.at),
                    logged.at,
                ),
            )?;
            transaction.last_insert_rowid()
        }
    };
    transaction.execute(
        "UPDATE work_entries
         SET state = ?2, did = ?3, broken = ?4, next = ?5, ended_at = max(ended_at, ?6)
         WHERE id = ?1",
        (
            id,
            logged.state.key(),
            text(&logged.did),
            text(&logged.broken),
            text(&logged.next),
            logged.at,
        ),
    )?;
    // The user knows where they left off when they add a feature afterwards.
    if logged.source != BY_HAND {
        cards::from_entry(&transaction, id)?;
    }
    transaction.commit()?;
    Ok(())
}

pub fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&line, config::ENTRY_FEATURE_LENGTH)
}

/// The user's own words as a new entry. Returns its id, to add pictures to it.
///
/// `session` is the one it is about, or empty.
pub fn add_note(
    connection: &Connection,
    project_id: i64,
    session: &str,
    note: &str,
    at: i64,
) -> Result<i32> {
    connection.execute(
        "INSERT INTO work_entries (project_id, source, session, note, started_at, ended_at)
         VALUES (?1, 'me', ?2, ?3, ?4, ?4)",
        (project_id, session, checked_note(note)?, at),
    )?;
    Ok(connection.query_row("SELECT last_insert_rowid()", [], |row| row.get(0))?)
}

pub fn set_note(connection: &Connection, id: i64, note: &str) -> Result<()> {
    connection.execute(
        "UPDATE work_entries SET note = ?2 WHERE id = ?1",
        (id, checked_note(note)?),
    )?;
    Ok(())
}

fn checked_note(note: &str) -> Result<&str> {
    let note = note.trim();
    if note.chars().count() > config::INBOX_TEXT_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "That note is longer than {} characters.",
            config::INBOX_TEXT_LENGTH
        )));
    }
    Ok(note)
}

/// The user knows better than the AI whether something works.
pub fn set_state(connection: &Connection, id: i64, state: WorkState) -> Result<()> {
    connection.execute(
        "UPDATE work_entries SET state = ?2 WHERE id = ?1 AND source <> 'me'",
        (id, state.key()),
    )?;
    Ok(())
}

/// Its pictures stay with the project.
pub fn delete(connection: &Connection, id: i64) -> Result<()> {
    connection.execute("DELETE FROM work_entries WHERE id = ?1", [id])?;
    Ok(())
}

/// Everything of a project, newest first, with its pictures. Also returns when
/// each one began, and the session it belongs to.
pub fn of_project(
    connection: &Connection,
    data_dir: &Path,
    project_id: i64,
) -> Result<Vec<(WorkEntry, i64, String)>> {
    let mut pictures = inbox::of_entries(connection, data_dir, project_id)?;
    Ok(connection
        .prepare_cached(
            "SELECT id, source, feature, state, did, broken, next, note, ended_at, started_at,
                    session
             FROM work_entries WHERE project_id = ?1 ORDER BY ended_at DESC, id DESC",
        )?
        .query_map([project_id], |row| {
            let id = row.get(0)?;
            let state: Option<String> = row.get(3)?;
            let entry = WorkEntry {
                id,
                source: row.get(1)?,
                feature: row.get(2)?,
                // The table allows nothing else.
                state: state.and_then(|key| serde_json::from_value(key.into()).ok()),
                did: row.get(4)?,
                broken: row.get(5)?,
                next: row.get(6)?,
                note: row.get(7)?,
                at: row.get(8)?,
                items: pictures.remove(&id).unwrap_or_default(),
            };
            Ok((entry, row.get(9)?, row.get(10)?))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::inbox::Source;
    use chrono_tz::Europe::Rome;

    /// 2026-01-05 10:00 in Rome, a Monday.
    const MONDAY: i64 = 1_767_603_600;
    const HOUR: i64 = 3600;
    const CALENDAR: Calendar<chrono_tz::Tz> = Calendar {
        zone: Rome,
        cutoff_hour: 4,
    };

    fn with_data(check: impl FnOnce(&mut Connection, &Path)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at)
                     VALUES (1, 'One', '', 0), (2, 'Two', '', 0);
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one'), (2, 2, 'two');",
                )?;
                check(c, dir.path());
                Ok(())
            })
            .unwrap();
    }

    fn report(feature: &str, since: i64, at: i64) -> Logged {
        Logged {
            repo: "one".into(),
            session: "s".into(),
            source: "claude".into(),
            feature: feature.into(),
            state: WorkState::Untested,
            kind: None,
            did: format!("did {feature}"),
            broken: String::new(),
            next: "Try it".into(),
            since,
            at,
            day: None,
        }
    }

    fn all(c: &Connection, dir: &Path) -> Vec<WorkEntry> {
        let entries = of_project(c, dir, 1).unwrap();
        entries.into_iter().map(|(entry, _, _)| entry).collect()
    }

    #[test]
    fn the_same_feature_is_updated_and_the_users_note_stays() {
        with_data(|c, dir| {
            assert!(log(c, &CALENDAR, &report("Dark mode", MONDAY, MONDAY + 60)).unwrap());
            set_note(c, 1, " looks nice ").unwrap();
            set_state(c, 1, WorkState::Broken).unwrap();
            assert_eq!(all(c, dir)[0].state, Some(WorkState::Broken));
            let again = Logged {
                state: WorkState::Works,
                ..report(" dark  MODE", MONDAY, MONDAY + HOUR)
            };
            log(c, &CALENDAR, &again).unwrap();
            let entries = all(c, dir);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].feature, "Dark mode");
            assert_eq!(entries[0].note, "looks nice");
            assert_eq!(entries[0].state, Some(WorkState::Works));
            assert_eq!(entries[0].at, MONDAY + HOUR);

            // The next day it is a new entry, and it starts that day.
            let tuesday = MONDAY + 24 * HOUR;
            log(c, &CALENDAR, &report("Dark mode", MONDAY, tuesday)).unwrap();
            let entries = of_project(c, dir, 1).unwrap();
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].1, tuesday - 6 * HOUR);
        });
    }

    #[test]
    fn old_work_lands_on_its_day() {
        with_data(|c, dir| {
            c.execute_batch(&format!(
                "INSERT INTO chats (project_id, session, day, asked, files, started_at, ended_at)
                 VALUES (1, 's', '2026-01-05', '[]', '[]', {MONDAY}, {});",
                MONDAY + HOUR
            ))
            .unwrap();
            let now = MONDAY + 30 * 24 * HOUR;
            log(c, &CALENDAR, &report("New", now, now)).unwrap();
            for day in ["2026-01-05", "2026-01-04"] {
                let old = Logged {
                    day: Some(day.parse().unwrap()),
                    ..report("Old", now, now)
                };
                log(c, &CALENDAR, &old).unwrap();
                // Saying it again changes nothing.
                log(c, &CALENDAR, &old).unwrap();
            }
            let entries = all(c, dir);
            let found: Vec<_> = entries.iter().map(|e| (e.feature.as_str(), e.at)).collect();
            assert_eq!(found[..2], [("New", now), ("Old", MONDAY + HOUR)]);
            assert_eq!(entries.len(), 3);
            assert_eq!(CALENDAR.day_of(entries[2].at).to_string(), "2026-01-04");
            let card = cards::of_project(c, 1, 1).unwrap().remove(0);
            assert!(
                card.text.doing.starts_with("New"),
                "where the user left off"
            );
        });
    }

    #[test]
    fn a_repo_without_a_project_is_refused() {
        with_data(|c, dir| {
            let unknown = Logged {
                repo: "elsewhere".into(),
                ..report("X", MONDAY, MONDAY)
            };
            assert!(!log(c, &CALENDAR, &unknown).unwrap());
            assert!(all(c, dir).is_empty());
        });
    }

    #[test]
    fn the_user_can_add_a_feature() {
        with_data(|c, dir| {
            let add = |c: &mut Connection, name: &str, state| {
                add_feature(c, &CALENDAR, 1, "s", name, state, MONDAY)
            };
            assert!(add(c, " ", WorkState::Works).is_err());
            add(c, "Login", WorkState::Broken).unwrap();
            add(c, "login", WorkState::Works).unwrap();
            let entries = all(c, dir);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].state, Some(WorkState::Works));
            // It says nothing about where the user left off.
            assert!(cards::of_project(c, 1, 9).unwrap().is_empty());
        });
    }

    #[test]
    fn pictures_stay_with_the_project_when_an_entry_is_deleted() {
        with_data(|c, dir| {
            let id = add_note(c, 1, "", "see this", MONDAY).unwrap();
            let stored = inbox::store(dir, "a.png", std::io::empty()).unwrap();
            stored
                .add(c, Source::Paste, Some(1), Some(id.into()), MONDAY)
                .unwrap();
            assert_eq!(all(c, dir)[0].items.len(), 1);
            delete(c, id.into()).unwrap();
            assert!(all(c, dir).is_empty());
            assert_eq!(inbox::of_project(c, dir, 1).unwrap().len(), 1);
        });
    }

    #[test]
    fn a_report_is_also_where_the_user_left_off() {
        with_data(|c, _| {
            log(c, &CALENDAR, &report("A", MONDAY, MONDAY + 60)).unwrap();
            log(c, &CALENDAR, &report("A", MONDAY, MONDAY + HOUR)).unwrap();
            let found = cards::of_project(c, 1, 9).unwrap();
            assert_eq!(found.len(), 1);
            let card = &found[0];
            assert_eq!(card.text.doing, "A: did A");
            assert_eq!(card.text.next, "Try it");
            assert_eq!(card.source, "claude");
            assert!(!card.queued);
            assert_eq!(card.session_end, MONDAY + HOUR);
        });
    }
}
