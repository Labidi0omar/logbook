//! A project's history, as its page shows it: one card per AI session and day,
//! with what was asked, what came of it, the user's notes and the commits. Also
//! where every feature stands now.

use std::collections::HashMap;
use std::path::Path;

use chrono::TimeZone;
use rusqlite::Connection;
use serde::Serialize;
use ts_rs::TS;

use crate::chats::Request;
use crate::config;
use crate::days::Calendar;
use crate::entries::{self, WorkEntry, WorkState};
use crate::error::Result;
use crate::history::{self, GitCommit};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Story {
    /// Newest first.
    pub sessions: Vec<WorkSession>,
    /// The ones worked on last come first.
    pub features: Vec<Feature>,
}

/// One session of an AI on one day, or a single note.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct WorkSession {
    /// Stays the same when something is added.
    pub key: String,
    /// `YYYY-MM-DD`
    pub day: String,
    /// The AI's session. Empty for what isn't about one.
    pub session: String,
    /// What Claude Code keeps of it, if it was found.
    pub chat_id: Option<i32>,
    /// Which AI, `user`, or `me` for a note on its own.
    pub source: String,
    pub title: String,
    pub asked: Vec<Request>,
    pub files: Vec<String>,
    /// Oldest first.
    pub features: Vec<WorkEntry>,
    /// Oldest first.
    pub notes: Vec<WorkEntry>,
    /// Newest first.
    pub commits: Vec<GitCommit>,
    #[ts(type = "number")]
    pub start: i64,
    #[ts(type = "number")]
    pub end: i64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Feature {
    /// The latest report about it. The state can be changed there.
    pub entry_id: i32,
    pub name: String,
    pub state: WorkState,
    pub did: String,
    pub broken: String,
    pub next: String,
    #[ts(type = "number")]
    pub at: i64,
    /// How many times it was worked on.
    pub sessions: u32,
}

pub fn load<Tz: TimeZone>(
    connection: &Connection,
    data_dir: &Path,
    calendar: &Calendar<Tz>,
    project_id: i64,
) -> Result<Story> {
    let mut sessions = chats(connection, project_id)?;
    let mut places: HashMap<(String, String), usize> = sessions
        .iter()
        .enumerate()
        .map(|(place, s)| ((s.session.clone(), s.day.clone()), place))
        .collect();
    let mut features: Vec<(String, Feature)> = Vec::new();

    for (entry, start, session) in entries::of_project(connection, data_dir, project_id)? {
        if let Some(state) = entry.state {
            count(&mut features, &entry, state);
        }
        let day = calendar.day_of(entry.at).to_string();
        let known = (!session.is_empty())
            .then(|| places.get(&(session.clone(), day.clone())).copied())
            .flatten();
        let place = known.unwrap_or_else(|| {
            places.insert((session.clone(), day.clone()), sessions.len());
            sessions.push(WorkSession {
                key: format!("entry-{}", entry.id),
                day,
                session,
                chat_id: None,
                source: entry.source.clone(),
                title: String::new(),
                asked: Vec::new(),
                files: Vec::new(),
                features: Vec::new(),
                notes: Vec::new(),
                commits: Vec::new(),
                start,
                end: entry.at,
            });
            sessions.len() - 1
        });
        let group = &mut sessions[place];
        if entry.source == "me" {
            group.notes.insert(0, entry);
        } else {
            if group.source == "me" {
                group.source.clone_from(&entry.source);
            }
            group.start = group.start.min(start);
            group.end = group.end.max(entry.at);
            group.features.insert(0, entry);
        }
    }
    place_commits(connection, project_id, &mut sessions)?;
    sessions.sort_by(|a, b| b.end.cmp(&a.end).then_with(|| b.key.cmp(&a.key)));
    Ok(Story {
        sessions,
        features: features.into_iter().map(|(_, feature)| feature).collect(),
    })
}

/// The entries come newest first, so the first one says how it is now.
fn count(features: &mut Vec<(String, Feature)>, entry: &WorkEntry, state: WorkState) {
    let name = entry.feature.to_lowercase();
    match features.iter_mut().find(|(known, _)| *known == name) {
        Some((_, feature)) => feature.sessions += 1,
        None => features.push((
            name,
            Feature {
                entry_id: entry.id,
                name: entry.feature.clone(),
                state,
                did: entry.did.clone(),
                broken: entry.broken.clone(),
                next: entry.next.clone(),
                at: entry.at,
                sessions: 1,
            },
        )),
    }
}

fn chats(connection: &Connection, project_id: i64) -> Result<Vec<WorkSession>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, session, day, title, asked, files, started_at, ended_at FROM chats
         WHERE project_id = ?1 AND NOT hidden",
    )?;
    let rows = statement.query_map([project_id], |row| {
        let id: i32 = row.get(0)?;
        let chat = WorkSession {
            key: format!("chat-{id}"),
            chat_id: Some(id),
            session: row.get(1)?,
            day: row.get(2)?,
            source: "claude".into(),
            title: row.get(3)?,
            asked: Vec::new(),
            files: Vec::new(),
            features: Vec::new(),
            notes: Vec::new(),
            commits: Vec::new(),
            start: row.get(6)?,
            end: row.get(7)?,
        };
        Ok((chat, row.get::<_, String>(4)?, row.get::<_, String>(5)?))
    })?;
    let mut chats = Vec::new();
    for row in rows {
        let (mut chat, asked, files) = row?;
        chat.asked = serde_json::from_str(&asked)?;
        chat.files = serde_json::from_str(&files)?;
        chats.push(chat);
    }
    Ok(chats)
}

/// Gives each commit to the session it was made during.
fn place_commits(
    connection: &Connection,
    project_id: i64,
    sessions: &mut [WorkSession],
) -> Result<()> {
    // The session that ended first gets it: later ones may only cover it because
    // they were open.
    let mut by_end: Vec<&mut WorkSession> = sessions
        .iter_mut()
        .filter(|session| !matches!(session.source.as_str(), "me" | entries::BY_HAND))
        .collect();
    by_end.sort_by_key(|session| session.end);
    let Some(start) = by_end.iter().map(|session| session.start).min() else {
        return Ok(());
    };
    for (_, commit) in history::commits_since(connection, Some(project_id), start)? {
        // Often the commit is the last step, after the report.
        let late = commit.at - config::ENTRY_COMMIT_SECONDS;
        let first = by_end.partition_point(|session| session.end < late);
        let owner = by_end[first..].iter_mut().find(|s| s.start <= commit.at);
        if let Some(session) = owner {
            session.commits.push(commit);
        }
    }
    Ok(())
}

/// The features an AI should know by name, the latest first.
pub fn known_features(connection: &Connection, project_id: i64) -> Result<Vec<String>> {
    Ok(connection
        .prepare_cached(
            // With max() the other columns come from the same row.
            "SELECT feature, state, max(ended_at) AS latest FROM work_entries
             WHERE project_id = ?1 AND state IS NOT NULL
             GROUP BY lower(feature) ORDER BY latest DESC LIMIT ?2",
        )?
        .query_map((project_id, config::KNOWN_FEATURES), |row| {
            let (name, state): (String, String) = (row.get(0)?, row.get(1)?);
            Ok(format!("{name} ({state})"))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::entries::{add_note, log, Logged};
    use chrono_tz::Europe::Rome;

    /// 2026-01-05 10:00 in Rome.
    const T: i64 = 1_767_603_600;
    const HOUR: i64 = 3600;
    const CALENDAR: Calendar<chrono_tz::Tz> = Calendar {
        zone: Rome,
        cutoff_hour: 4,
    };

    fn story(prepare: impl FnOnce(&mut Connection)) -> Story {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'One', '', 0);
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one');",
                )?;
                prepare(c);
                load(c, dir.path(), &CALENDAR, 1)
            })
            .unwrap()
    }

    fn chat(c: &Connection, session: &str, start: i64, end: i64) {
        c.execute(
            "INSERT INTO chats (project_id, session, day, title, asked, files, started_at, ended_at)
             VALUES (1, ?1, '2026-01-05', 'Title', '[{\"at\": 5, \"text\": \"do it\"}]', '[\"a\"]',
                     ?2, ?3)",
            (session, start, end),
        )
        .unwrap();
    }

    fn report(c: &mut Connection, session: &str, feature: &str, state: WorkState, at: i64) {
        let logged = Logged {
            repo: "one".into(),
            session: session.into(),
            source: "claude".into(),
            feature: feature.into(),
            state,
            kind: None,
            did: "x".into(),
            broken: String::new(),
            next: String::new(),
            since: at - 60,
            at,
            day: None,
        };
        log(c, &CALENDAR, &logged).unwrap();
    }

    #[test]
    fn a_session_holds_everything_about_it() {
        let story = story(|c| {
            chat(c, "s", T, T + HOUR);
            report(c, "s", "A", WorkState::Works, T + 600);
            report(c, "s", "B", WorkState::Broken, T + 700);
            add_note(c, 1, "s", "nice", T + HOUR).unwrap();
            add_note(c, 1, "", "alone", T + 2 * HOUR).unwrap();
            add_note(c, 1, "", "alone too", T + 2 * HOUR + 1).unwrap();
            // From an AI whose sessions can't be read.
            report(c, "other", "C", WorkState::Untested, T + 3 * HOUR);
        });
        let found: Vec<_> = story
            .sessions
            .iter()
            .map(|s| (s.source.as_str(), s.features.len(), s.notes.len()))
            .collect();
        let expected = [
            ("claude", 1, 0),
            ("me", 0, 1),
            ("me", 0, 1),
            ("claude", 2, 1),
        ];
        assert_eq!(found, expected);
        let session = &story.sessions[3];
        assert_eq!(session.title, "Title");
        assert_eq!(session.asked[0].text, "do it");
        assert_eq!(session.files, ["a"]);
        assert_eq!(session.features[0].feature, "A");
    }

    #[test]
    fn commits_go_to_the_session_that_ended_first() {
        let story = story(|c| {
            chat(c, "long", T, T + 5 * HOUR);
            chat(c, "short", T + HOUR, T + 2 * HOUR);
            for (hash, at) in [
                ("before", T - 60),
                ("in-long", T + 60),
                ("in-short", T + HOUR + 60),
                ("after-short", T + 2 * HOUR + 60),
                ("in-long-again", T + 4 * HOUR),
                ("after", T + 6 * HOUR),
            ] {
                c.execute(
                    "INSERT INTO commits VALUES (?1, 1, ?2, '', 'Title', 0, 0, 0, 0)",
                    (hash, at),
                )
                .unwrap();
            }
        });
        let hashes = |place: usize| {
            let commits = story.sessions[place].commits.iter();
            commits.map(|c| c.hash.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(hashes(0), ["in-long-again", "in-long"]);
        assert_eq!(hashes(1), ["after-short", "in-short"]);
    }

    #[test]
    fn a_feature_is_as_its_last_session_left_it() {
        let mut known = Vec::new();
        let story = story(|c| {
            report(c, "s1", "Dark mode", WorkState::Broken, T);
            report(c, "s2", "dark mode", WorkState::Works, T + HOUR);
            report(c, "s2", "Login", WorkState::Untested, T + 2 * HOUR);
            known = known_features(c, 1).unwrap();
        });
        let found: Vec<_> = story
            .features
            .iter()
            .map(|f| (f.name.as_str(), f.state, f.sessions))
            .collect();
        let expected = [
            ("Login", WorkState::Untested, 1),
            ("dark mode", WorkState::Works, 2),
        ];
        assert_eq!(found, expected);
        assert_eq!(known, ["Login (untested)", "dark mode (works)"]);
    }
}
