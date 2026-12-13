//! Projects and their linked repos, as the UI sees them.

use std::path::{Path, PathBuf};

use chrono::TimeZone;
use git2::Repository;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use ts_rs::TS;

use crate::cards::{self, Card};
use crate::config;
use crate::days::{self, Calendar};
use crate::error::{AppError, Result};
use crate::inbox::{self, InboxItem};
use crate::settings::Settings;
use crate::status::{self, Status};
use crate::timers::{self, Timer};
use crate::{summarizer, tracking};

const MAX_NAME_LENGTH: usize = 80;

/// Times are UTC seconds. `i64` would become `bigint` in TypeScript.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Tracking {
    pub streak: u32,
    pub today_seconds: u32,
    pub today_commits: u32,
    /// The session started by hand that is running now.
    pub timer: Option<Timer>,
    /// AI providers that were turned off, with the reason.
    pub warnings: Vec<String>,
    /// Inbox items without a project.
    pub unsorted_items: u32,
    /// How many projects can be active at once.
    pub active_limit: u32,
    pub projects: Vec<Project>,
    pub colors: Vec<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Project {
    pub id: i32,
    pub name: String,
    pub color: String,
    pub status: Status,
    #[ts(type = "number | null")]
    pub frozen_at: Option<i64>,
    pub frozen_reason: Option<String>,
    /// There is a commit from today, made after it was frozen.
    pub frozen_work_today: bool,
    /// Since Monday.
    pub week_seconds: u32,
    #[ts(type = "number | null")]
    pub last_commit_at: Option<i64>,
    pub last_commit_title: Option<String>,
    /// An AI provider may read this project's repos.
    pub allow_ai: bool,
    /// The latest left-off card.
    pub card: Option<Card>,
    pub repos: Vec<Repo>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Repo {
    pub id: i32,
    pub path: String,
    pub name: String,
    /// The first import hasn't finished yet.
    pub importing: bool,
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Activity {
    /// Newest first.
    pub cards: Vec<Card>,
    /// Newest first.
    pub items: Vec<InboxItem>,
    pub sessions: Vec<Session>,
    pub commits: Vec<Commit>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Session {
    #[ts(type = "number")]
    pub start: i64,
    #[ts(type = "number")]
    pub end: i64,
    pub commits: u32,
    /// Started by hand.
    pub timed: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Commit {
    pub hash: String,
    #[ts(type = "number")]
    pub at: i64,
    /// The first line of the message.
    pub title: String,
    pub insertions: u32,
    pub deletions: u32,
    pub ignored: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct FoundRepo {
    pub path: String,
    pub name: String,
    /// The project it is already linked to.
    pub linked_to: Option<String>,
}

pub fn tracking<Tz: TimeZone>(connection: &Connection, zone: Tz, now: i64) -> Result<Tracking> {
    let settings = Settings::load(connection)?;
    let calendar = Calendar {
        zone,
        cutoff_hour: settings.day_cutoff_hour,
    };
    let today = calendar.day_of(now);
    let monday = days::monday(today);

    let (today_seconds, today_commits) = connection
        .query_row(
            "SELECT seconds, commits FROM daily_totals WHERE day = ?1",
            [today.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();

    let mut projects = connection
        .prepare(
            "SELECT id, name, color,
                    (SELECT coalesce(sum(seconds), 0) FROM daily_stats
                     WHERE project_id = projects.id AND day BETWEEN ?1 AND ?2),
                    (SELECT max(ts) FROM commits JOIN repos ON repos.id = repo_id
                     WHERE project_id = projects.id) AS last_commit,
                    (SELECT message FROM commits JOIN repos ON repos.id = repo_id
                     WHERE project_id = projects.id ORDER BY ts DESC LIMIT 1),
                    allow_ai, status, frozen_at, frozen_reason,
                    (SELECT max(ts) FROM commits JOIN repos ON repos.id = repo_id
                     WHERE project_id = projects.id AND NOT is_ignored AND ts > frozen_at)
             FROM projects ORDER BY last_commit DESC NULLS LAST, id DESC",
        )?
        .query_map([monday.to_string(), today.to_string()], |row| {
            let last_message: Option<String> = row.get(5)?;
            let frozen_work: Option<i64> = row.get(10)?;
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                status: row.get(7)?,
                frozen_at: row.get(8)?,
                frozen_reason: row.get(9)?,
                frozen_work_today: frozen_work.is_some_and(|at| calendar.day_of(at) == today),
                week_seconds: row.get(3)?,
                last_commit_at: row.get(4)?,
                last_commit_title: last_message.as_deref().map(title),
                allow_ai: row.get(6)?,
                card: None,
                repos: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for project in &mut projects {
        project.card = cards::of_project(connection, project.id.into(), 1)?.pop();
        project.repos = connection
            .prepare_cached(
                "SELECT id, path, last_scanned_at IS NULL AND last_error IS NULL, last_error
                 FROM repos WHERE project_id = ?1 ORDER BY path",
            )?
            .query_map([project.id], |row| {
                let path: String = row.get(1)?;
                Ok(Repo {
                    id: row.get(0)?,
                    name: folder_name(Path::new(&path)),
                    path,
                    importing: row.get(2)?,
                    problem: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }

    Ok(Tracking {
        streak: tracking::streak(connection, today)?,
        today_seconds,
        today_commits,
        timer: timers::running(connection)?,
        warnings: summarizer::warnings(connection)?,
        unsorted_items: inbox::unsorted_count(connection)?,
        active_limit: settings.active_project_limit,
        projects,
        colors: config::PROJECT_COLORS.map(String::from).to_vec(),
    })
}

pub fn activity(connection: &Connection, data_dir: &Path, project_id: i64) -> Result<Activity> {
    let sessions = connection
        .prepare(
            "SELECT start_ts, end_ts, commits, timed FROM sessions
             WHERE project_id = ?1 ORDER BY start_ts DESC LIMIT 10",
        )?
        .query_map([project_id], |row| {
            Ok(Session {
                start: row.get(0)?,
                end: row.get(1)?,
                commits: row.get(2)?,
                timed: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let commits = connection
        .prepare(
            "SELECT hash, ts, message, insertions, deletions, is_ignored
             FROM commits JOIN repos ON repos.id = repo_id
             WHERE project_id = ?1 ORDER BY ts DESC LIMIT 20",
        )?
        .query_map([project_id], |row| {
            let message: String = row.get(2)?;
            Ok(Commit {
                hash: row.get(0)?,
                at: row.get(1)?,
                title: title(&message),
                insertions: row.get(3)?,
                deletions: row.get(4)?,
                ignored: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Activity {
        cards: cards::of_project(connection, project_id, 30)?,
        items: inbox::of_project(connection, data_dir, project_id)?,
        sessions,
        commits,
    })
}

/// A new project starts out frozen when the limit of active ones is reached.
pub fn create(connection: &Connection, name: &str, now: i64) -> Result<i32> {
    let name = valid_name(name)?;
    let used = connection
        .prepare("SELECT color FROM projects")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    // The least used color, the first one on a tie.
    let color = config::PROJECT_COLORS
        .iter()
        .min_by_key(|color| used.iter().filter(|u| u == *color).count())
        .copied()
        .unwrap_or_default();
    Ok(connection.query_row(
        "INSERT INTO projects (name, color, created_at, status, frozen_at)
         VALUES (?1, ?2, ?3, iif(?4, 'active', 'frozen'), iif(?4, NULL, ?3)) RETURNING id",
        (name, color, now, status::has_room(connection)?),
        |row| row.get(0),
    )?)
}

pub fn update(connection: &Connection, id: i64, name: &str, color: &str) -> Result<()> {
    if !config::PROJECT_COLORS.contains(&color) {
        return Err(AppError::InvalidInput(
            "Pick one of the colors shown.".into(),
        ));
    }
    connection.execute(
        "UPDATE projects SET name = ?2, color = ?3 WHERE id = ?1",
        (id, valid_name(name)?, color),
    )?;
    Ok(())
}

pub fn valid_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::InvalidInput("Give the project a name.".into()));
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "Keep the name under {MAX_NAME_LENGTH} characters."
        )));
    }
    Ok(name)
}

pub fn with_owners(connection: &Connection, paths: Vec<PathBuf>) -> Result<Vec<FoundRepo>> {
    paths
        .into_iter()
        .map(|path| {
            Ok(FoundRepo {
                name: folder_name(&path),
                linked_to: owner(connection, &path)?,
                path: path.display().to_string(),
            })
        })
        .collect()
}

pub fn link(connection: &mut Connection, project_id: i64, paths: &[PathBuf]) -> Result<()> {
    let transaction = connection.transaction()?;
    for path in paths {
        Repository::open(path)?;
        let path = dunce::canonicalize(path)?;
        if let Some(project) = owner(&transaction, &path)? {
            return Err(AppError::InvalidInput(format!(
                "{} is already linked to {project}.",
                folder_name(&path)
            )));
        }
        transaction.execute(
            "INSERT INTO repos (project_id, path) VALUES (?1, ?2)",
            (project_id, path.display().to_string()),
        )?;
    }
    transaction.commit()?;
    Ok(())
}

pub fn owner(connection: &Connection, path: &Path) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT name FROM projects JOIN repos ON repos.project_id = projects.id
             WHERE path = ?1",
            [path.display().to_string()],
            |row| row.get(0),
        )
        .optional()?)
}

fn title(message: &str) -> String {
    message.lines().next().unwrap_or_default().to_owned()
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;
    use chrono_tz::Europe::Rome;

    /// 2026-01-05 10:00 in Rome, a Monday.
    const MONDAY: i64 = 1_767_603_600;

    #[test]
    fn the_week_starts_on_monday_after_the_cutoff() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                let id = create(c, "  One ", MONDAY)?;
                c.execute_batch(
                    "INSERT INTO daily_stats VALUES ('2026-01-04', 1, 100, 1), ('2026-01-05', 1, 20, 1);
                     INSERT INTO daily_totals (day, seconds, commits) VALUES ('2026-01-04', 100, 1), ('2026-01-05', 20, 1);",
                )?;
                let now = tracking(c, Rome, MONDAY)?;
                assert_eq!((now.streak, now.today_seconds, now.today_commits), (2, 20, 1));
                assert_eq!((now.projects[0].id, now.projects[0].week_seconds), (id, 20));
                assert_eq!(now.projects[0].name, "One");
                // 03:00 on Monday still belongs to Sunday, so to last week.
                let night = tracking(c, Rome, MONDAY - 7 * 3600)?;
                assert_eq!((night.today_seconds, night.projects[0].week_seconds), (100, 100));
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn only_todays_commits_after_the_freeze_are_pointed_out() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(&format!(
                    "INSERT INTO projects (id, name, color, created_at, status, frozen_at)
                     VALUES (1, 'P', '', 0, 'frozen', {MONDAY});
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'x');"
                ))?;
                let shown = |at: i64, ignored: bool, now: i64| {
                    c.execute(
                        "INSERT OR REPLACE INTO commits VALUES ('x', 1, ?1, '', '', 0, 0, 0, ?2)",
                        (at, ignored),
                    )?;
                    Ok::<_, AppError>(tracking(c, Rome, now)?.projects[0].frozen_work_today)
                };
                let later = MONDAY + 3600;
                assert!(!shown(MONDAY - 60, false, later)?, "before the freeze");
                assert!(shown(MONDAY + 60, false, later)?);
                assert!(!shown(MONDAY + 60, true, later)?, "ignored");
                assert!(!shown(MONDAY + 60, false, later + 86_400)?, "yesterday");
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn links_a_repo_once_and_rejects_other_folders() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("my-repo");
        Repository::init(&repo).unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                let id = create(c, "One", 0)?.into();
                assert!(link(c, id, &[dir.path().to_path_buf()]).is_err());
                link(c, id, std::slice::from_ref(&repo))?;
                let error = link(c, id, std::slice::from_ref(&repo))
                    .unwrap_err()
                    .to_string();
                assert_eq!(error, "my-repo is already linked to One.");
                let found = with_owners(c, crate::git::find_repos(dir.path()))?;
                assert_eq!(found[0].linked_to.as_deref(), Some("One"));
                assert!(tracking(c, Rome, MONDAY)?.projects[0].repos[0].importing);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn new_projects_get_different_colors_and_need_a_name() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                for n in 0..11 {
                    create(c, &format!("Project {n}"), 0)?;
                }
                let colors: usize =
                    c.query_row("SELECT count(DISTINCT color) FROM projects", [], |r| {
                        r.get(0)
                    })?;
                assert_eq!(colors, config::PROJECT_COLORS.len());
                assert!(create(c, "   ", 0).is_err());
                assert!(update(c, 1, "Fine", "red; }").is_err());
                Ok(())
            })
            .unwrap();
    }
}
