//! Sessions the user starts and stops by hand. At most one runs at a time.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use ts_rs::TS;

use crate::error::{AppError, Result};
use crate::{cards, config};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Timer {
    pub project_id: i32,
    /// UTC seconds.
    #[ts(type = "number")]
    pub start: i64,
}

pub fn running(connection: &Connection) -> Result<Option<Timer>> {
    Ok(connection
        .query_row(
            "SELECT project_id, start_ts FROM timers WHERE end_ts IS NULL",
            [],
            |row| {
                Ok(Timer {
                    project_id: row.get(0)?,
                    start: row.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Starts a session, and ends the one running on another project.
pub fn start(connection: &mut Connection, project_id: i64, now: i64) -> Result<()> {
    if running(connection)?.is_some_and(|timer| i64::from(timer.project_id) == project_id) {
        return Ok(());
    }
    let transaction = connection.transaction()?;
    end_at(&transaction, now)?;
    let started = transaction.execute(
        "INSERT INTO timers (project_id, start_ts, seen_ts)
         SELECT id, ?2, ?2 FROM projects WHERE id = ?1 AND status = 'active'",
        (project_id, now),
    )?;
    if started == 0 {
        return Err(AppError::InvalidInput(
            "Activate that project first.".into(),
        ));
    }
    transaction.commit()?;
    Ok(())
}

/// Ends the running session, if there is one, and queues its left-off card.
pub fn stop(connection: &mut Connection, now: i64) -> Result<()> {
    let transaction = connection.transaction()?;
    end_at(&transaction, now)?;
    transaction.commit()?;
    Ok(())
}

/// Ends the running session if it is on this project.
pub fn stop_project(connection: &Connection, project_id: i64, now: i64) -> Result<()> {
    if running(connection)?.is_some_and(|timer| i64::from(timer.project_id) == project_id) {
        end_at(connection, now)?;
    }
    Ok(())
}

/// Ends a session that was still running when Logbook last stopped.
pub fn recover(connection: &mut Connection) -> Result<()> {
    if let Some(seen) = last_seen(connection)? {
        stop(connection, seen)?;
    }
    Ok(())
}

/// Call this regularly. Returns whether a session is running.
pub fn keep_alive(connection: &mut Connection, now: i64) -> Result<bool> {
    let Some(seen) = last_seen(connection)? else {
        return Ok(false);
    };
    if now - seen > config::TIMER_SILENCE_SECONDS {
        stop(connection, seen)?;
        return Ok(false);
    }
    connection.execute("UPDATE timers SET seen_ts = ?1 WHERE end_ts IS NULL", [now])?;
    Ok(true)
}

fn last_seen(connection: &Connection) -> Result<Option<i64>> {
    Ok(connection
        .query_row(
            "SELECT seen_ts FROM timers WHERE end_ts IS NULL",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

fn end_at(connection: &Connection, end: i64) -> Result<()> {
    let Some(timer) = running(connection)? else {
        return Ok(());
    };
    if end - timer.start < config::SHORTEST_TIMED_SECONDS {
        connection.execute("DELETE FROM timers WHERE end_ts IS NULL", [])?;
        return Ok(());
    }
    connection.execute("UPDATE timers SET end_ts = ?1 WHERE end_ts IS NULL", [end])?;
    cards::create(connection, timer.project_id.into(), timer.start, end)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn with_projects(check: impl FnOnce(&mut Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at)
                     VALUES (1, 'One', '', 0), (2, 'Two', '', 0);",
                )?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    /// Ended sessions as project, start and end.
    fn ended(c: &Connection) -> Vec<(i64, i64, i64)> {
        c.prepare("SELECT project_id, start_ts, end_ts FROM timers WHERE end_ts NOT NULL")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn cards(c: &Connection) -> i64 {
        c.query_row("SELECT count(*) FROM cards WHERE queued", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn starting_another_project_ends_the_first() {
        with_projects(|c| {
            start(c, 1, 1000).unwrap();
            start(c, 1, 2000).unwrap();
            start(c, 2, 5000).unwrap();
            let expected = Timer {
                project_id: 2,
                start: 5000,
            };
            assert_eq!(running(c).unwrap(), Some(expected));
            assert_eq!(ended(c), [(1, 1000, 5000)]);
            assert_eq!(cards(c), 1);
            assert!(start(c, 99, 6000).is_err());
            assert_eq!(running(c).unwrap(), Some(expected), "nothing was changed");
        });
    }

    #[test]
    fn a_misclick_leaves_nothing_behind() {
        with_projects(|c| {
            start(c, 1, 1000).unwrap();
            stop(c, 1059).unwrap();
            assert_eq!((ended(c).len(), cards(c)), (0, 0));
            stop(c, 2000).unwrap();
        });
    }

    #[test]
    fn sleep_or_a_crash_adds_no_time() {
        with_projects(|c| {
            start(c, 1, 0).unwrap();
            assert!(keep_alive(c, 600).unwrap());
            assert!(!keep_alive(c, 30_000).unwrap());
            start(c, 2, 40_000).unwrap();
            assert!(keep_alive(c, 40_300).unwrap());
            recover(c).unwrap();
            assert_eq!(ended(c), [(1, 0, 600), (2, 40_000, 40_300)]);
            assert_eq!(running(c).unwrap(), None);
        });
    }
}
