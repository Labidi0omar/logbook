//! A copy of the database every day, in case something goes wrong with it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use chrono::{Local, NaiveDate};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use ts_rs::TS;

use crate::db::Db;
use crate::error::{AppError, Result};
use crate::{config, DataDir};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Backups {
    pub count: u32,
    #[ts(type = "number | null")]
    pub latest_at: Option<i64>,
    /// Why the last one failed.
    pub problem: Option<String>,
}

/// Why the last backup failed.
#[derive(Default)]
pub struct Problem(Mutex<Option<String>>);

pub fn start(app: &AppHandle) -> Result<()> {
    app.manage(Problem::default());
    let app = app.clone();
    std::thread::Builder::new()
        .name("backup".into())
        .spawn(move || loop {
            let data_dir = &app.state::<DataDir>().0;
            let result = app
                .state::<Db>()
                // Only checks that it can be used. The copy is made without
                // keeping the rest of the app waiting.
                .with(|_| Ok(()))
                .and_then(|()| back_up(data_dir, Local::now().date_naive()));
            if let Err(error) = &result {
                eprintln!("The daily backup failed: {error}");
            }
            *app.state::<Problem>()
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = result.err().map(|e| e.to_string());
            std::thread::sleep(config::BACKUP_INTERVAL);
        })?;
    Ok(())
}

pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(config::BACKUP_FOLDER)
}

/// Does nothing if there is already one from this day.
fn back_up(data_dir: &Path, day: NaiveDate) -> Result<()> {
    let folder = folder(data_dir);
    let target = folder.join(format!("{}{day}.db", config::BACKUP_PREFIX));
    if target.exists() {
        return Ok(());
    }
    fs::create_dir_all(&folder)?;
    // It gets its real name once it is complete.
    let part = folder.join("unfinished.db");
    if part.exists() {
        fs::remove_file(&part)?;
    }
    let database = Connection::open_with_flags(
        data_dir.join(config::DATABASE_FILE),
        OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    database.busy_timeout(std::time::Duration::from_secs(5))?;
    let path = part
        .to_str()
        .ok_or_else(|| AppError::InvalidInput("The data folder has an unusual name.".into()))?;
    database.execute("VACUUM INTO ?1", [path])?;
    // A damaged copy must not push out a good one.
    let copy = Connection::open_with_flags(&part, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let state: String = copy.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    drop(copy);
    if state != "ok" {
        let _ = fs::remove_file(&part);
        return Err(AppError::InvalidInput(format!(
            "The database is damaged: {state}"
        )));
    }
    fs::rename(&part, &target)?;
    keep_latest(&folder, config::BACKUP_PREFIX, config::BACKUPS_KEPT)
}

/// Their names hold the time, so sorting them by name sorts them by age.
fn list(folder: &Path, prefix: &str) -> Result<Vec<PathBuf>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

pub fn keep_latest(folder: &Path, prefix: &str, count: usize) -> Result<()> {
    let files = list(folder, prefix)?;
    for old in files.iter().rev().skip(count) {
        fs::remove_file(old)?;
    }
    Ok(())
}

pub fn status(data_dir: &Path, problem: &Problem) -> Result<Backups> {
    let files = list(&folder(data_dir), config::BACKUP_PREFIX)?;
    let latest_at = files
        .last()
        .and_then(|file| file.metadata().ok()?.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|age| i64::try_from(age.as_secs()).ok());
    Ok(Backups {
        count: u32::try_from(files.len()).unwrap_or(u32::MAX),
        latest_at,
        problem: problem
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn day(number: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, number).unwrap()
    }

    #[test]
    fn makes_one_a_day_and_keeps_the_last_seven() {
        let dir = tempfile::tempdir().unwrap();
        // It stays open, like in the app.
        let db = Db::open(&dir.path().join(config::DATABASE_FILE));
        let add = |name: &str| {
            db.with(|c| {
                c.execute(
                    "INSERT INTO goals (title, created_at) VALUES (?1, 0)",
                    [name],
                )?;
                Ok(())
            })
            .unwrap();
        };
        add("first");
        back_up(dir.path(), day(1)).unwrap();
        add("later that day");
        back_up(dir.path(), day(1)).unwrap();
        let goals = |number: u32| -> u32 {
            let path = folder(dir.path()).join(format!("logbook-2026-06-{number:02}.db"));
            Connection::open(path)
                .unwrap()
                .query_row("SELECT count(*) FROM goals", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(goals(1), 1);

        let other = folder(dir.path()).join("my own file.txt");
        fs::write(&other, "").unwrap();
        for number in 2..=9 {
            back_up(dir.path(), day(number)).unwrap();
        }
        assert_eq!(goals(9), 2);
        let status = status(dir.path(), &Problem::default()).unwrap();
        assert_eq!(status.count, 7);
        assert!(status.latest_at.is_some());
        let files = list(&folder(dir.path()), config::BACKUP_PREFIX).unwrap();
        assert!(files[0].ends_with("logbook-2026-06-03.db"));
        assert!(other.exists());
    }

    #[test]
    fn a_damaged_database_does_not_replace_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(config::DATABASE_FILE);
        drop(Db::open(&path));
        for number in 1..=7 {
            back_up(dir.path(), day(number)).unwrap();
        }
        fs::write(&path, "not a database".repeat(500)).unwrap();
        assert!(back_up(dir.path(), day(8)).is_err());
        let files = list(&folder(dir.path()), config::BACKUP_PREFIX).unwrap();
        assert_eq!(files.len(), 7);
        assert!(files[0].ends_with("logbook-2026-06-01.db"));
    }
}
