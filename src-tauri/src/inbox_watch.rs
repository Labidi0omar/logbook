//! Adds new files from a folder the user picked, for example one their phone
//! syncs its screenshots to. The files there are only read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use chrono::Local;
use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, Result};
use crate::inbox::{self, Source};
use crate::settings::Settings;
use crate::{config, scanner, DataDir};

/// Size and time of the last change. Different ones mean different content.
type Stamp = (i64, i64);

/// What the UI shows about the watched folder, if something is wrong.
#[derive(Default)]
pub struct Problem(Mutex<Option<String>>);

impl Problem {
    pub fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns whether it is different now.
    fn set(&self, problem: Option<String>) -> bool {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *current != problem;
        *current = problem;
        changed
    }
}

pub fn start(app: &AppHandle) -> Result<()> {
    app.manage(Problem::default());
    let app = app.clone();
    std::thread::Builder::new()
        .name("inbox".into())
        .spawn(move || {
            let db = app.state::<Db>();
            let data_dir = app.state::<DataDir>();
            let mut watch = Watch::default();
            loop {
                let added = watch.check(&db, &data_dir.0).unwrap_or_else(|error| {
                    eprintln!("Checking the watched folder failed: {error}");
                    false
                });
                if app.state::<Problem>().set(watch.problem()) || added {
                    scanner::announce(&app);
                }
                // Not the system's notifications: those miss files on network
                // and cloud drives, and can keep the folder from being moved.
                std::thread::sleep(config::INBOX_INTERVAL);
            }
        })?;
    Ok(())
}

/// Files in the folder that are worth adding. Call this before saving the
/// setting, so a wrong folder is refused.
pub fn existing_files(folder: &str, data_dir: &Path) -> Result<HashMap<PathBuf, Stamp>> {
    if folder.is_empty() {
        return Ok(HashMap::new());
    }
    let path = Path::new(folder);
    let unreadable = |error| AppError::InvalidInput(format!("That folder can't be read: {error}"));
    let real_path = dunce::canonicalize(path).map_err(unreadable)?;
    if real_path.starts_with(dunce::canonicalize(data_dir)?) {
        return Err(AppError::InvalidInput(
            "That folder is Logbook's own. Pick another one.".into(),
        ));
    }
    list(path)
}

/// Starts over with a new folder: what is already in it isn't added.
pub fn skip(connection: &mut Connection, files: &HashMap<PathBuf, Stamp>) -> Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute("DELETE FROM watched_files", [])?;
    for (path, stamp) in files {
        remember(&transaction, path, *stamp)?;
    }
    transaction.commit()?;
    Ok(())
}

fn remember(connection: &Connection, path: &Path, (size, modified): Stamp) -> Result<()> {
    connection
        .prepare_cached("INSERT OR REPLACE INTO watched_files VALUES (?1, ?2, ?3)")?
        .execute((path.display().to_string(), size, modified))?;
    Ok(())
}

/// Only files directly in the folder, without hidden and half-synced ones.
fn list(folder: &Path) -> Result<HashMap<PathBuf, Stamp>> {
    let mut files = HashMap::new();
    for entry in std::fs::read_dir(folder)? {
        // A file can disappear while the folder is being read.
        let Ok((entry, metadata)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let skipped = name.starts_with(['.', '~'])
            || config::INBOX_SKIPPED.iter().any(|end| name.ends_with(end));
        if !metadata.is_file() || metadata.len() == 0 || skipped {
            continue;
        }
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_millis());
        let stamp = (
            i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            i64::try_from(modified).unwrap_or(i64::MAX),
        );
        files.insert(entry.path(), stamp);
    }
    Ok(files)
}

#[derive(Default)]
struct Watch {
    folder: String,
    /// New files. One is added once it looks the same twice in a row, because
    /// it may still be arriving.
    arriving: HashMap<PathBuf, Stamp>,
    /// The folder can't be read, or a file can't be copied. Tried again.
    blocked: Option<String>,
    /// The last file that was left out for good.
    skipped: Option<String>,
}

impl Watch {
    fn problem(&self) -> Option<String> {
        self.blocked.clone().or_else(|| self.skipped.clone())
    }

    /// Returns whether something was added.
    fn check(&mut self, db: &Db, data_dir: &Path) -> Result<bool> {
        let folder = db
            .with(|connection| Settings::load(connection))?
            .inbox_folder;
        if folder != self.folder {
            *self = Self {
                folder,
                ..Self::default()
            };
        }
        self.blocked = None;
        if self.folder.is_empty() {
            return Ok(false);
        }
        let files = match list(Path::new(&self.folder)) {
            Ok(files) => files,
            Err(error) => {
                self.blocked = Some(format!("The watched folder can't be read: {error}"));
                return Ok(false);
            }
        };
        let known: HashMap<String, Stamp> = db.with(|connection| {
            Ok(connection
                .prepare_cached("SELECT path, size, modified FROM watched_files")?
                .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
                .collect::<rusqlite::Result<_>>()?)
        })?;
        let before = std::mem::take(&mut self.arriving);
        let mut new: Vec<_> = files
            .into_iter()
            .filter(|(path, stamp)| known.get(&path.display().to_string()) != Some(stamp))
            .collect();
        new.sort_by_key(|(_, (_, modified))| *modified);
        let mut added = false;
        for (path, stamp) in new {
            if before.get(&path) == Some(&stamp) {
                added |= self.add(db, data_dir, &path, stamp)?;
            } else {
                self.arriving.insert(path, stamp);
            }
        }
        Ok(added)
    }

    fn add(&mut self, db: &Db, data_dir: &Path, path: &Path, stamp: Stamp) -> Result<bool> {
        let too_large = u64::try_from(stamp.0).is_ok_and(|s| s > config::INBOX_MAX_FILE_BYTES);
        if too_large {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            self.skipped = Some(format!("{} It wasn't added.", inbox::too_large(&name)));
            db.with(|connection| remember(connection, path, stamp))?;
            return Ok(false);
        }
        let stored = match inbox::copy(data_dir, path) {
            Ok(stored) => stored,
            Err(error) => {
                // Often another program still has it open. Try again next time.
                self.blocked = Some(error.to_string());
                self.arriving.insert(path.to_owned(), stamp);
                return Ok(false);
            }
        };
        let added = db.with(|connection| {
            // The user may have picked another folder during the copy.
            if Settings::load(connection)?.inbox_folder != self.folder {
                return Ok(false);
            }
            let transaction = connection.transaction()?;
            remember(&transaction, path, stamp)?;
            stored.add(
                &transaction,
                Source::Watch,
                None,
                None,
                Local::now().timestamp(),
            )?;
            transaction.commit()?;
            Ok(true)
        });
        if !matches!(added, Ok(true)) {
            stored.discard();
        }
        added
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        db: Db,
        data: tempfile::TempDir,
        phone: tempfile::TempDir,
        watch: Watch,
    }

    impl Fixture {
        fn new() -> Self {
            let data = tempfile::tempdir().unwrap();
            let f = Self {
                db: Db::open(&data.path().join("logbook.db")),
                data,
                phone: tempfile::tempdir().unwrap(),
                watch: Watch::default(),
            };
            f.put("old.png", "old");
            f.pick(f.phone.path());
            f
        }

        fn pick(&self, folder: &Path) {
            let folder = folder.display().to_string();
            let files = existing_files(&folder, self.data.path()).unwrap();
            self.db
                .with(|c| {
                    let settings = Settings {
                        inbox_folder: folder,
                        ..Settings::default()
                    };
                    settings.save(c)?;
                    skip(c, &files)
                })
                .unwrap();
        }

        fn put(&self, name: &str, content: &str) {
            fs::write(self.phone.path().join(name), content).unwrap();
        }

        fn check(&mut self) -> bool {
            self.watch.check(&self.db, self.data.path()).unwrap()
        }

        fn names(&self) -> Vec<String> {
            let inbox = self.db.with(|c| inbox::load(c, self.data.path(), None));
            let mut names: Vec<_> = inbox
                .unwrap()
                .unsorted
                .into_iter()
                .map(|i| i.name)
                .collect();
            names.sort();
            names
        }
    }

    #[test]
    fn only_new_files_are_added_and_only_once() {
        let mut f = Fixture::new();
        assert!(!f.check() && !f.check());
        f.put("new.png", "new");
        assert!(!f.check(), "it may still be arriving");
        assert!(f.check());
        assert!(!f.check() && !f.check());
        assert_eq!(f.names(), ["new.png"]);
        assert!(f.phone.path().join("new.png").exists());

        // Files that came while Logbook was closed are found too.
        f.put("later.png", "later");
        f.watch = Watch::default();
        f.check();
        f.check();
        assert_eq!(f.names(), ["later.png", "new.png"]);
    }

    #[test]
    fn a_file_is_added_once_it_stops_growing() {
        let mut f = Fixture::new();
        for content in ["a", "ab", "abc"] {
            f.put("video.mp4", content);
            assert!(!f.check());
        }
        assert!(f.check());
    }

    #[test]
    fn leftovers_of_syncing_are_skipped() {
        let mut f = Fixture::new();
        for name in [
            ".hidden.png",
            "~syncthing~a.png",
            "a.png.crdownload",
            "b.TMP",
            "desktop.ini",
        ] {
            f.put(name, "x");
        }
        f.put("empty.png", "");
        fs::create_dir(f.phone.path().join("folder")).unwrap();
        f.check();
        f.check();
        assert!(f.names().is_empty());
    }

    #[test]
    fn a_missing_folder_is_reported_until_it_is_back() {
        let mut f = Fixture::new();
        let (here, away) = (f.phone.path().to_owned(), f.data.path().join("away"));
        fs::rename(&here, &away).unwrap();
        f.check();
        assert!(f.watch.problem().unwrap().contains("can't be read"));
        fs::rename(&away, &here).unwrap();
        f.check();
        f.check();
        assert_eq!(f.watch.problem(), None);
        assert!(f.names().is_empty(), "nothing was added again");
    }

    #[test]
    fn logbooks_own_folder_is_refused() {
        let f = Fixture::new();
        let own = inbox::folder(f.data.path());
        fs::create_dir_all(&own).unwrap();
        for folder in [own.as_path(), f.data.path(), Path::new("/no/such/folder")] {
            assert!(existing_files(&folder.display().to_string(), f.data.path()).is_err());
        }
        assert!(existing_files("", f.data.path()).unwrap().is_empty());
    }
}
