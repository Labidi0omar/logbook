//! The first page: every session of the last weeks, and what comes next in each
//! project.

use std::collections::HashMap;

use chrono::{Days, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use ts_rs::TS;

use crate::config::HOME_DAYS;
use crate::days::Calendar;
use crate::error::Result;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Home {
    /// `YYYY-MM-DD`, the last day that is shown.
    pub today: String,
    /// Oldest first.
    pub sessions: Vec<Pebble>,
    pub projects: Vec<Place>,
}

/// One session, and what came of it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Pebble {
    pub project_id: i32,
    /// `YYYY-MM-DD`, the day it began.
    pub day: String,
    #[ts(type = "number")]
    pub start: i64,
    #[ts(type = "number")]
    pub end: i64,
    pub commits: u32,
    /// The feature that was worked on, or else the name of the chat or of the
    /// last commit. It can be empty.
    pub title: String,
    /// What was reported about the feature.
    pub did: String,
}

/// Where a project stands.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Place {
    pub project_id: i32,
    /// When the last session ended.
    #[ts(type = "number | null")]
    pub last_at: Option<i64>,
    pub step: Option<Step>,
    /// The last session of Claude Code, to go on with.
    pub chat_id: Option<i32>,
}

/// What comes next.
#[derive(Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Step {
    /// The card that says so.
    pub card_id: i32,
    pub text: String,
}

struct Report {
    day: NaiveDate,
    at: i64,
    feature: String,
    did: String,
}

pub fn load<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    now: i64,
) -> Result<Home> {
    let today = calendar.day_of(now);
    let first = calendar
        .start_of(today - Days::new(HOME_DAYS - 1))
        .unwrap_or(i64::MAX);
    let reports = reports(connection, calendar, first)?;

    let mut statement = connection.prepare_cached(
        "SELECT project_id, start_ts, end_ts, commits,
                coalesce(
                    (SELECT nullif(title, '') FROM chats
                     WHERE project_id = sessions.project_id AND NOT hidden
                       AND started_at <= end_ts AND ended_at >= start_ts
                     ORDER BY ended_at DESC LIMIT 1),
                    (SELECT message FROM commits JOIN repos ON repos.id = repo_id
                     WHERE project_id = sessions.project_id AND NOT is_ignored
                       AND ts BETWEEN start_ts AND end_ts
                     ORDER BY ts DESC LIMIT 1),
                    '')
         FROM sessions WHERE start_ts >= ?1 ORDER BY start_ts, id",
    )?;
    let sessions = statement
        .query_map([first], |row| {
            let (project_id, start, end): (i32, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let day = calendar.day_of(start);
            let report = reports.get(&project_id).and_then(|all| {
                // The one from this session, or else the nearest of that day.
                all.iter()
                    .filter(|report| report.day == day)
                    .min_by_key(|report| (distance(report.at, start, end), -report.at))
            });
            let name: String = row.get(4)?;
            Ok(Pebble {
                project_id,
                day: day.to_string(),
                start,
                end,
                commits: row.get(3)?,
                title: report.map_or_else(
                    || name.lines().next().unwrap_or_default().to_owned(),
                    |report| report.feature.clone(),
                ),
                did: report.map_or_else(String::new, |report| report.did.clone()),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let projects = connection
        .prepare_cached(
            "SELECT id, (SELECT max(end_ts) FROM sessions WHERE project_id = projects.id),
                    (SELECT id FROM chats WHERE project_id = projects.id AND NOT hidden
                     ORDER BY ended_at DESC LIMIT 1)
             FROM projects",
        )?
        .query_map([], |row| {
            Ok(Place {
                project_id: row.get(0)?,
                last_at: row.get(1)?,
                step: None,
                chat_id: row.get(2)?,
            })
        })?
        .map(|place| {
            let place = place?;
            let step = step(connection, place.project_id)?;
            Ok(Place { step, ..place })
        })
        .collect::<Result<_>>()?;
    Ok(Home {
        today: today.to_string(),
        sessions,
        projects,
    })
}

fn distance(at: i64, start: i64, end: i64) -> i64 {
    (start - at).max(at - end).max(0)
}

fn reports<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    first: i64,
) -> Result<HashMap<i32, Vec<Report>>> {
    let mut reports: HashMap<i32, Vec<Report>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT project_id, ended_at, feature, did FROM work_entries
         WHERE source <> 'me' AND ended_at >= ?1",
    )?;
    let mut rows = statement.query([first])?;
    while let Some(row) = rows.next()? {
        let at = row.get(1)?;
        reports.entry(row.get(0)?).or_default().push(Report {
            day: calendar.day_of(at),
            at,
            feature: row.get(2)?,
            did: row.get(3)?,
        });
    }
    Ok(reports)
}

/// The latest one that still stands: a later report about the same feature
/// replaces it, and a card that isn't about a feature lasts until the next card.
fn step(connection: &Connection, project_id: i32) -> Result<Option<Step>> {
    Ok(connection
        .prepare_cached(
            "SELECT cards.id, iif(cards.note <> '', cards.note, cards.next)
             FROM cards LEFT JOIN work_entries AS entry ON entry.id = entry_id
             WHERE cards.project_id = ?1 AND NOT step_done
               AND (cards.note <> '' OR cards.next <> '')
               AND NOT iif(entry_id IS NULL,
                   EXISTS (SELECT 1 FROM cards AS later
                           WHERE later.project_id = ?1 AND NOT later.queued
                             AND (later.session_end, later.id) > (cards.session_end, cards.id)),
                   EXISTS (SELECT 1 FROM work_entries AS later
                           WHERE later.project_id = ?1 AND later.state IS NOT NULL
                             AND lower(later.feature) = lower(entry.feature)
                             AND (later.ended_at, later.id) > (entry.ended_at, entry.id)))
             ORDER BY session_end DESC, cards.id DESC LIMIT 1",
        )?
        .query_row([project_id], |row| {
            Ok(Step {
                card_id: row.get(0)?,
                text: row.get(1)?,
            })
        })
        .optional()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cards;
    use crate::db::Db;
    use crate::entries::{self, Logged, WorkState};
    use chrono_tz::Europe::Rome;

    /// 2026-01-05 10:00 in Rome.
    const T: i64 = 1_767_603_600;
    const HOUR: i64 = 3600;
    const DAY: i64 = 24 * HOUR;
    const CALENDAR: Calendar<chrono_tz::Tz> = Calendar {
        zone: Rome,
        cutoff_hour: 4,
    };

    fn with_project(check: impl FnOnce(&mut Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'One', '', 0);
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one');",
                )?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    fn report(c: &mut Connection, feature: &str, next: &str, at: i64) {
        let logged = Logged {
            repo: "one".into(),
            session: "s".into(),
            source: "claude".into(),
            feature: feature.into(),
            state: WorkState::Works,
            kind: None,
            did: format!("did {feature}"),
            broken: String::new(),
            next: next.into(),
            since: at,
            at,
            day: None,
        };
        entries::log(c, &CALENDAR, &logged).unwrap();
    }

    fn next(c: &Connection) -> Option<String> {
        step(c, 1).unwrap().map(|step| step.text)
    }

    #[test]
    fn done_shows_the_step_before_it() {
        with_project(|c| {
            assert_eq!(next(c), None);
            report(c, "Login", "Test it on a phone", T);
            report(c, "Map", "Draw the lakes", T + HOUR);
            assert_eq!(next(c).as_deref(), Some("Draw the lakes"));

            let done = step(c, 1).unwrap().unwrap().card_id;
            cards::finish_step(c, done.into(), true).unwrap();
            assert_eq!(next(c).as_deref(), Some("Test it on a phone"));
            cards::finish_step(c, done.into(), false).unwrap();
            assert_eq!(next(c).as_deref(), Some("Draw the lakes"));

            // The same report again leaves it done, a new step doesn't.
            cards::finish_step(c, done.into(), true).unwrap();
            report(c, "Map", "Draw the lakes", T + HOUR + 60);
            assert_eq!(next(c).as_deref(), Some("Test it on a phone"));
            report(c, "Map", "Draw the rivers", T + HOUR + 120);
            assert_eq!(next(c).as_deref(), Some("Draw the rivers"));
        });
    }

    #[test]
    fn a_later_report_replaces_a_step() {
        with_project(|c| {
            report(c, "Login", "Test it on a phone", T);
            report(c, "login", "", T + DAY);
            assert_eq!(next(c), None);
            cards::create(c, 1, T + DAY, T + DAY + HOUR).unwrap();
            let card = cards::of_project(c, 1, 1).unwrap().remove(0);
            cards::set_note(c, card.id.into(), "Call the bank").unwrap();
            assert_eq!(next(c).as_deref(), Some("Call the bank"));
        });
    }

    #[test]
    fn a_session_tells_what_came_of_it() {
        with_project(|c| {
            c.execute_batch(&format!(
                "INSERT INTO sessions (project_id, start_ts, end_ts, commits) VALUES
                     (1, {}, {}, 1), (1, {T}, {}, 0), (1, {}, {}, 1);
                 INSERT INTO commits VALUES ('a', 1, {}, '', 'Fix the map\n\nMore', 0, 0, 0, 0);",
                T - 90 * DAY,
                T - 90 * DAY + HOUR,
                T + HOUR,
                T + DAY,
                T + DAY + HOUR,
                T + DAY + 60,
            ))
            .unwrap();
            report(c, "Login", "", T + 1800);
            let home = load(c, &CALENDAR, T + 2 * DAY).unwrap();
            let found: Vec<_> = home
                .sessions
                .iter()
                .map(|s| (s.day.as_str(), s.title.as_str(), s.did.as_str()))
                .collect();
            let expected = [
                ("2026-01-05", "Login", "did Login"),
                ("2026-01-06", "Fix the map", ""),
            ];
            assert_eq!(found, expected);
            assert_eq!(home.today, "2026-01-07");
            assert_eq!(home.projects[0].last_at, Some(T + DAY + HOUR));
        });
    }
}
