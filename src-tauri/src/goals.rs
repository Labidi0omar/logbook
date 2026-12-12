//! Dated milestones with a checklist. Work on linked projects counts toward them.

use chrono::{Datelike, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::days::{self, Calendar};
use crate::error::{AppError, Result};
use crate::{config, sessions};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Goal {
    pub id: i32,
    pub title: String,
    /// `YYYY-MM-DD`
    pub deadline: Option<String>,
    /// Until the deadline. Negative once it has passed.
    pub days_left: Option<i32>,
    /// The deadline has passed and not everything is done.
    pub overdue: bool,
    pub items: Vec<GoalItem>,
    pub project_ids: Vec<i32>,
    /// Since Monday, on the linked projects. Time spent on two at once counts once.
    pub week_seconds: u32,
    pub week_commits: u32,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct GoalItem {
    pub id: i32,
    pub text: String,
    pub done: bool,
    /// `YYYY-MM-DD`
    pub due: Option<String>,
    pub days_left: Option<i32>,
    pub overdue: bool,
}

/// Only what is given changes, so two quick edits can't undo each other. An
/// empty day removes it.
#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct GoalEdit {
    pub title: Option<String>,
    pub deadline: Option<String>,
}

/// Works like `GoalEdit`.
#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct ItemEdit {
    pub text: Option<String>,
    pub done: Option<bool>,
    pub due: Option<String>,
}

/// The nearest deadline first, goals without one last.
pub fn all<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    now: i64,
) -> Result<Vec<Goal>> {
    // A deadline ends at midnight, whatever the hour the user's day ends.
    let date = Calendar {
        zone: calendar.zone.clone(),
        cutoff_hour: 0,
    }
    .day_of(now);
    let mut goals = connection
        .prepare_cached("SELECT id, title, deadline FROM goals ORDER BY deadline NULLS LAST, id")?
        .query_map([], |row| {
            let deadline: Option<String> = row.get(2)?;
            Ok(Goal {
                id: row.get(0)?,
                title: row.get(1)?,
                days_left: days_left(deadline.as_deref(), date),
                deadline,
                overdue: false,
                items: Vec::new(),
                project_ids: Vec::new(),
                week_seconds: 0,
                week_commits: 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let today = calendar.day_of(now);
    for goal in &mut goals {
        goal.items = items(connection, goal.id, date)?;
        let finished = !goal.items.is_empty() && goal.items.iter().all(|item| item.done);
        goal.overdue = !finished && goal.days_left.is_some_and(|days| days < 0);
        goal.project_ids = connection
            .prepare_cached("SELECT id FROM projects WHERE goal_id = ?1 ORDER BY name")?
            .query_map([goal.id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        (goal.week_seconds, goal.week_commits) = effort(connection, calendar, goal.id, today)?;
    }
    Ok(goals)
}

fn items(connection: &Connection, goal_id: i32, date: NaiveDate) -> Result<Vec<GoalItem>> {
    Ok(connection
        .prepare_cached(
            "SELECT id, text, done, due FROM goal_items WHERE goal_id = ?1 ORDER BY id",
        )?
        .query_map([goal_id], |row| {
            let done = row.get(2)?;
            let due: Option<String> = row.get(3)?;
            let days_left = days_left(due.as_deref(), date);
            Ok(GoalItem {
                id: row.get(0)?,
                text: row.get(1)?,
                done,
                overdue: !done && days_left.is_some_and(|days| days < 0),
                due,
                days_left,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn days_left(day: Option<&str>, date: NaiveDate) -> Option<i32> {
    let day: NaiveDate = day?.parse().ok()?;
    i32::try_from((day - date).num_days()).ok()
}

fn effort<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    goal_id: i32,
    today: NaiveDate,
) -> Result<(u32, u32)> {
    let monday = days::monday(today);
    let commits = connection
        .prepare_cached(
            "SELECT coalesce(sum(commits), 0) FROM daily_stats
             JOIN projects ON projects.id = project_id WHERE goal_id = ?1 AND day >= ?2",
        )?
        .query_row((goal_id, monday.to_string()), |row| row.get(0))?;
    let Some(start) = calendar.start_of(monday) else {
        return Ok((0, commits));
    };
    let spans = connection
        .prepare_cached(
            "SELECT max(start_ts, ?2), end_ts FROM sessions
             JOIN projects ON projects.id = project_id WHERE goal_id = ?1 AND end_ts > ?2",
        )?
        .query_map((goal_id, start), |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    let seconds: i64 = sessions::union(spans)
        .into_iter()
        .map(|(start, end)| end - start)
        .sum();
    Ok((u32::try_from(seconds).unwrap_or_default(), commits))
}

pub fn create(connection: &Connection, title: &str, now: i64) -> Result<i32> {
    Ok(connection.query_row(
        "INSERT INTO goals (title, created_at) VALUES (?1, ?2) RETURNING id",
        (valid_text(title)?, now),
        |row| row.get(0),
    )?)
}

pub fn update(connection: &Connection, id: i64, edit: &GoalEdit) -> Result<()> {
    let title = edit.title.as_deref().map(valid_text).transpose()?;
    let deadline = edit.deadline.as_deref().map(valid_day).transpose()?;
    connection.execute(
        "UPDATE goals SET title = coalesce(?2, title),
                          deadline = iif(?3 IS NULL, deadline, nullif(?3, '')) WHERE id = ?1",
        (id, title, deadline),
    )?;
    Ok(())
}

/// Its projects stay, without a goal.
pub fn delete(connection: &Connection, id: i64) -> Result<()> {
    connection.execute("DELETE FROM goals WHERE id = ?1", [id])?;
    Ok(())
}

/// A project counts toward one goal at most.
pub fn link(connection: &Connection, project_id: i64, goal_id: Option<i64>) -> Result<()> {
    connection.execute(
        "UPDATE projects SET goal_id = ?2 WHERE id = ?1",
        (project_id, goal_id),
    )?;
    Ok(())
}

pub fn add_item(connection: &Connection, goal_id: i64, text: &str) -> Result<()> {
    connection.execute(
        "INSERT INTO goal_items (goal_id, text) VALUES (?1, ?2)",
        (goal_id, valid_text(text)?),
    )?;
    Ok(())
}

pub fn update_item(connection: &Connection, id: i64, edit: &ItemEdit) -> Result<()> {
    let text = edit.text.as_deref().map(valid_text).transpose()?;
    let due = edit.due.as_deref().map(valid_day).transpose()?;
    connection.execute(
        "UPDATE goal_items SET text = coalesce(?2, text), done = coalesce(?3, done),
                               due = iif(?4 IS NULL, due, nullif(?4, '')) WHERE id = ?1",
        (id, text, edit.done, due),
    )?;
    Ok(())
}

pub fn delete_item(connection: &Connection, id: i64) -> Result<()> {
    connection.execute("DELETE FROM goal_items WHERE id = ?1", [id])?;
    Ok(())
}

fn valid_text(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::InvalidInput("Write something first.".into()));
    }
    if text.chars().count() > config::GOAL_TEXT_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "Keep it under {} characters.",
            config::GOAL_TEXT_LENGTH
        )));
    }
    Ok(text)
}

/// Always `YYYY-MM-DD`, so sorting the text sorts the days. Empty stays empty.
fn valid_day(day: &str) -> Result<String> {
    if day.is_empty() {
        return Ok(String::new());
    }
    match day.parse::<NaiveDate>() {
        Ok(day) if (2000..=9999).contains(&day.year()) => Ok(day.to_string()),
        _ => Err(AppError::InvalidInput("That isn't a full date.".into())),
    }
}

/// Adds the goals this build starts with, once. The user can delete them, so
/// this has to be remembered. `titles` are separated by tabs.
pub fn add_first(connection: &mut Connection, titles: &str, now: i64) -> Result<()> {
    let transaction = connection.transaction()?;
    let is_first = transaction.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('first_goals_added', 'true')",
        [],
    )?;
    if is_first == 1 {
        for title in titles.split('\t').filter(|title| !title.trim().is_empty()) {
            create(&transaction, title, now)?;
        }
    }
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;
    use chrono_tz::Europe::Rome;

    const CALENDAR: Calendar<chrono_tz::Tz> = Calendar {
        zone: Rome,
        cutoff_hour: 4,
    };

    fn at(text: &str) -> i64 {
        let naive = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        Rome.from_local_datetime(&naive).unwrap().timestamp()
    }

    fn with_db(check: impl FnOnce(&mut Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at)
                     VALUES (1, 'One', '', 0), (2, 'Two', '', 0), (3, 'Other', '', 0);",
                )?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    fn due(day: &str) -> GoalEdit {
        GoalEdit {
            deadline: Some(day.into()),
            ..GoalEdit::default()
        }
    }

    #[test]
    fn days_are_counted_to_midnight() {
        with_db(|c| {
            create(c, "No deadline", 0).unwrap();
            let id = create(c, " Thesis ", 0).unwrap().into();
            update(c, id, &due("2026-06-10")).unwrap();
            let look = |now: &str| {
                let goal = all(c, &CALENDAR, at(now)).unwrap().remove(0);
                (goal.title, goal.days_left, goal.overdue)
            };
            assert_eq!(look("2026-06-01 12:00"), ("Thesis".into(), Some(9), false));
            assert_eq!(look("2026-06-10 23:59"), ("Thesis".into(), Some(0), false));
            // Still the 10th for the streak, but the deadline has passed.
            assert_eq!(look("2026-06-11 00:30"), ("Thesis".into(), Some(-1), true));
        });
    }

    #[test]
    fn finished_things_are_not_overdue() {
        with_db(|c| {
            let id = create(c, "Goal", 0).unwrap().into();
            update(c, id, &due("2026-06-10")).unwrap();
            add_item(c, id, "first").unwrap();
            let first_due = ItemEdit {
                due: Some("2026-06-05".into()),
                ..ItemEdit::default()
            };
            let look = || {
                let goal = all(c, &CALENDAR, at("2026-06-20 12:00")).unwrap().remove(0);
                (goal.overdue, goal.items[0].overdue)
            };
            update_item(c, 1, &first_due).unwrap();
            assert_eq!(look(), (true, true));
            let done = ItemEdit {
                done: Some(true),
                ..ItemEdit::default()
            };
            update_item(c, 1, &done).unwrap();
            assert_eq!(look(), (false, false));
            let item = all(c, &CALENDAR, 0).unwrap().remove(0).items.remove(0);
            assert_eq!(item.text, "first", "the rest stays");
            assert_eq!(item.due.as_deref(), Some("2026-06-05"));
        });
    }

    #[test]
    fn effort_counts_shared_time_once_and_starts_on_monday() {
        with_db(|c| {
            let id = create(c, "Goal", 0).unwrap().into();
            link(c, 1, Some(id)).unwrap();
            link(c, 2, Some(id)).unwrap();
            // Monday the 1st begins at 04:00.
            for (project, start, end) in [
                (1, "2026-06-01 03:00", "2026-06-01 05:00"),
                (1, "2026-06-02 10:00", "2026-06-02 12:00"),
                (2, "2026-06-02 11:00", "2026-06-02 13:00"),
                (3, "2026-06-02 15:00", "2026-06-02 18:00"),
                (2, "2026-05-28 10:00", "2026-05-28 12:00"),
            ] {
                c.execute(
                    "INSERT INTO sessions (project_id, start_ts, end_ts, commits)
                     VALUES (?1, ?2, ?3, 0)",
                    (project, at(start), at(end)),
                )
                .unwrap();
            }
            c.execute_batch(
                "INSERT INTO daily_stats VALUES ('2026-05-31', 1, 0, 5), ('2026-06-02', 1, 0, 2),
                    ('2026-06-02', 2, 0, 1), ('2026-06-02', 3, 0, 7);",
            )
            .unwrap();
            let goal = all(c, &CALENDAR, at("2026-06-03 12:00")).unwrap().remove(0);
            assert_eq!((goal.week_seconds, goal.week_commits), (4 * 3600, 3));
            assert_eq!(goal.project_ids, [1, 2]);
        });
    }

    #[test]
    fn deleting_a_goal_keeps_its_projects() {
        with_db(|c| {
            let id = create(c, "Goal", 0).unwrap().into();
            link(c, 1, Some(id)).unwrap();
            add_item(c, id, "item").unwrap();
            delete(c, id).unwrap();
            let left: (i64, i64) = c
                .query_row(
                    "SELECT (SELECT count(*) FROM projects WHERE goal_id IS NULL),
                            (SELECT count(*) FROM goal_items)",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(left, (3, 0));
        });
    }

    #[test]
    fn bad_input_is_refused() {
        with_db(|c| {
            assert!(create(c, "  ", 0).is_err());
            assert!(create(c, &"x".repeat(config::GOAL_TEXT_LENGTH + 1), 0).is_err());
            let id = create(c, "Goal", 0).unwrap().into();
            for bad in ["soon", "2026-02-30", "0002-01-01"] {
                assert!(update(c, id, &due(bad)).is_err(), "{bad}");
            }
            update(c, id, &due("")).unwrap();
            assert!(add_item(c, 99, "no such goal").is_err());
        });
    }

    #[test]
    fn the_first_goals_are_added_only_once() {
        with_db(|c| {
            let count = |c: &Connection| all(c, &CALENDAR, 0).unwrap().len();
            add_first(c, "One\tTwo", 0).unwrap();
            assert_eq!(count(c), 2);
            delete(c, 1).unwrap();
            add_first(c, "One\tTwo", 0).unwrap();
            assert_eq!(count(c), 1, "a deleted one doesn't come back");
            // The marker sits between the settings and must not disturb them.
            let settings = crate::settings::Settings::load(c).unwrap();
            assert_eq!(settings, crate::settings::Settings::default());
        });
    }
}
