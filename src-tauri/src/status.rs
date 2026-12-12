//! Which projects are active, frozen or done. Only a few can be active at once.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cards::clip;
use crate::error::{AppError, Result};
use crate::settings::Settings;
use crate::{config, timers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Status {
    Active,
    /// Set aside. Its commits are still tracked.
    Frozen,
    Done,
}

impl FromSql for Status {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "active" => Ok(Self::Active),
            "frozen" => Ok(Self::Frozen),
            "done" => Ok(Self::Done),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

/// A project to set aside, and why.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct Freeze {
    pub project_id: i32,
    /// Can be empty.
    pub reason: String,
}

pub fn active_count(connection: &Connection) -> Result<u32> {
    Ok(connection.query_row(
        "SELECT count(*) FROM projects WHERE status = 'active'",
        [],
        |row| row.get(0),
    )?)
}

pub fn has_room(connection: &Connection) -> Result<bool> {
    Ok(active_count(connection)? < Settings::load(connection)?.active_project_limit)
}

/// Makes a project active. When the limit is reached, another one has to be
/// frozen in the same step.
pub fn activate(
    connection: &mut Connection,
    project_id: i64,
    make_room: Option<&Freeze>,
    now: i64,
) -> Result<()> {
    let transaction = connection.transaction()?;
    if let Some(other) = make_room {
        freeze(&transaction, other, now)?;
    } else if !has_room(&transaction)? {
        return Err(AppError::InvalidInput(
            "Freeze an active project first to make room.".into(),
        ));
    }
    let changed = transaction.execute(
        "UPDATE projects SET status = 'active', frozen_at = NULL, frozen_reason = NULL
         WHERE id = ?1 AND status <> 'active'",
        [project_id],
    )?;
    if changed == 0 {
        return Err(AppError::InvalidInput(
            "That project is already active, or gone.".into(),
        ));
    }
    transaction.commit()?;
    Ok(())
}

/// Sets an active project aside. Ends its session if one is running.
pub fn freeze(connection: &Connection, project: &Freeze, now: i64) -> Result<()> {
    let reason = clip(project.reason.trim(), config::FREEZE_REASON_LENGTH);
    let changed = connection.execute(
        "UPDATE projects SET status = 'frozen', frozen_at = ?2, frozen_reason = nullif(?3, '')
         WHERE id = ?1 AND status = 'active'",
        (project.project_id, now, reason),
    )?;
    if changed == 0 {
        return Err(AppError::InvalidInput("That project isn't active.".into()));
    }
    timers::stop_project(connection, project.project_id.into(), now)
}

/// Ends its session if one is running.
pub fn finish(connection: &Connection, project_id: i64, now: i64) -> Result<()> {
    connection.execute(
        "UPDATE projects SET status = 'done', frozen_at = NULL, frozen_reason = NULL
         WHERE id = ?1",
        [project_id],
    )?;
    timers::stop_project(connection, project_id, now)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::Status::{Active, Done, Frozen};
    use super::*;
    use crate::db::Db;
    use crate::projects;

    /// Three projects with the default limit of 2, so the third starts out frozen.
    fn with_projects(check: impl FnOnce(&mut Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                for name in ["One", "Two", "Three"] {
                    projects::create(c, name, 0)?;
                }
                check(c);
                Ok(())
            })
            .unwrap();
    }

    fn statuses(c: &Connection) -> Vec<Status> {
        c.prepare("SELECT status FROM projects ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn freeze_with(project_id: i32, reason: &str) -> Freeze {
        Freeze {
            project_id,
            reason: reason.into(),
        }
    }

    #[test]
    fn activating_over_the_limit_needs_another_one_frozen() {
        with_projects(|c| {
            assert_eq!(statuses(c), [Active, Active, Frozen]);
            assert!(activate(c, 3, None, 10).is_err());
            assert_eq!(statuses(c), [Active, Active, Frozen]);

            activate(c, 3, Some(&freeze_with(1, "  waiting for a reply ")), 10).unwrap();
            assert_eq!(statuses(c), [Frozen, Active, Active]);
            let frozen: (i64, String) = c
                .query_row(
                    "SELECT frozen_at, frozen_reason FROM projects WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(frozen, (10, "waiting for a reply".into()));
        });
    }

    #[test]
    fn a_failed_swap_changes_nothing() {
        with_projects(|c| {
            // The one to freeze isn't active, then the one to activate already is.
            assert!(activate(c, 3, Some(&freeze_with(3, "")), 10).is_err());
            assert!(activate(c, 2, Some(&freeze_with(1, "")), 10).is_err());
            assert!(activate(c, 99, Some(&freeze_with(1, "")), 10).is_err());
            assert_eq!(statuses(c), [Active, Active, Frozen]);
        });
    }

    #[test]
    fn a_finished_project_makes_room() {
        with_projects(|c| {
            finish(c, 1, 10).unwrap();
            activate(c, 3, None, 10).unwrap();
            assert_eq!(statuses(c), [Done, Active, Active]);
        });
    }

    #[test]
    fn freezing_ends_only_that_projects_session() {
        with_projects(|c| {
            timers::start(c, 1, 1000).unwrap();
            freeze(c, &freeze_with(2, ""), 5000).unwrap();
            assert!(timers::running(c).unwrap().is_some());
            freeze(c, &freeze_with(1, ""), 5000).unwrap();
            assert!(timers::running(c).unwrap().is_none());
            let cards: i64 = c
                .query_row("SELECT count(*) FROM cards WHERE project_id = 1", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(cards, 1);
            assert!(
                timers::start(c, 1, 6000).is_err(),
                "frozen can't be started"
            );
        });
    }
}
