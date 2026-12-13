//! Screenshots, files and text notes. Files are copied into Logbook's own
//! folder; the originals are never touched.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cards::clip;
use crate::config;
use crate::db::Db;
use crate::error::{AppError, Result};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Inbox {
    /// Items without a project, newest first.
    pub unsorted: Vec<InboxItem>,
    /// The latest items that have one.
    pub sorted: Vec<InboxItem>,
    /// Why the watched folder doesn't work, or which file was skipped.
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct InboxItem {
    pub id: i32,
    /// `image`, `file` or `text`.
    pub kind: String,
    /// The original file name. Empty for text.
    pub name: String,
    /// Logbook's own copy.
    pub path: Option<String>,
    pub text: Option<String>,
    pub note: String,
    /// `drop`, `paste` or `watch`.
    pub source: String,
    #[ts(type = "number")]
    pub at: i64,
    pub project_id: Option<i32>,
    /// It was made into an idea.
    pub planned: bool,
    /// A guess, for items without a project.
    pub suggested_id: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Drop,
    Paste,
    Watch,
}

impl Source {
    fn key(self) -> &'static str {
        match self {
            Self::Drop => "drop",
            Self::Paste => "paste",
            Self::Watch => "watch",
        }
    }
}

/// What the UI sends along with a pasted file.
#[derive(Debug, Deserialize)]
pub struct Pasted {
    pub name: String,
    pub project_id: Option<i64>,
    /// The entry in the history it belongs to.
    #[serde(default)]
    pub entry_id: Option<i64>,
}

/// A copy of a file that has no row in the database yet.
pub struct Stored {
    name: String,
    stored_name: String,
    path: PathBuf,
}

/// Where the copies are kept.
pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(config::INBOX_FOLDER)
}

/// Copies a file into the inbox folder. This can take long (a synced file may
/// still have to be downloaded), so don't hold the database meanwhile.
pub fn copy(data_dir: &Path, original: &Path) -> Result<Stored> {
    let name = original.file_name().map_or_else(
        || original.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    if original.is_dir() {
        return Err(AppError::InvalidInput(format!("“{name}” is a folder.")));
    }
    let unreadable =
        |error: io::Error| AppError::InvalidInput(format!("“{name}” couldn't be copied: {error}"));
    let file = File::open(original).map_err(unreadable)?;
    store(data_dir, &name, file)
}

pub fn store(data_dir: &Path, name: &str, content: impl Read) -> Result<Stored> {
    let folder = folder(data_dir);
    fs::create_dir_all(&folder)?;
    let (stored_name, path, mut file) = new_file(&folder, name)?;
    let stored = Stored {
        name: clip(name, config::INBOX_NAME_LENGTH),
        stored_name,
        path,
    };
    // One byte over the limit is enough to know.
    let copied = io::copy(
        &mut content.take(config::INBOX_MAX_FILE_BYTES + 1),
        &mut file,
    );
    drop(file);
    let problem = match copied {
        Ok(size) if size <= config::INBOX_MAX_FILE_BYTES => return Ok(stored),
        Ok(_) => too_large(name),
        Err(error) => AppError::InvalidInput(format!("“{name}” couldn't be copied: {error}")),
    };
    stored.discard();
    Err(problem)
}

pub fn too_large(name: &str) -> AppError {
    let limit = config::INBOX_MAX_FILE_BYTES / 1_000_000;
    AppError::InvalidInput(format!("“{name}” is larger than {limit} MB."))
}

/// Files get a new name, because two can be called the same. The extension
/// stays, so other apps still know what they are.
fn new_file(folder: &Path, name: &str) -> Result<(String, PathBuf, File)> {
    let extension = extension(name)
        .filter(|e| e.len() <= 10 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let time = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let mut number = 1;
    loop {
        let stored_name = format!("{time}-{number}{extension}");
        let path = folder.join(&stored_name);
        match File::create_new(&path) {
            Ok(file) => return Ok((stored_name, path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error.into()),
        }
    }
}

fn extension(name: &str) -> Option<String> {
    let extension = Path::new(name).extension()?;
    Some(extension.to_string_lossy().to_lowercase())
}

impl Stored {
    /// Removes the copy. If that fails, a file nobody uses stays behind.
    pub fn discard(&self) {
        let _ = fs::remove_file(&self.path);
    }

    /// The copy's name in the inbox folder.
    pub fn stored_name(&self) -> &str {
        &self.stored_name
    }

    /// Gives the copy this name in the inbox folder, or drops it if that file is
    /// there already. Returns false, and changes nothing, if another file has
    /// the name.
    pub fn rename(&mut self, stored_name: &str) -> Result<bool> {
        let target = self.path.with_file_name(stored_name);
        if target.exists() {
            if fs::read(&target)? != fs::read(&self.path)? {
                return Ok(false);
            }
            self.discard();
        } else {
            fs::rename(&self.path, &target)?;
            self.path = target;
            self.stored_name = stored_name.to_owned();
        }
        Ok(true)
    }

    pub fn add(
        &self,
        connection: &Connection,
        source: Source,
        project_id: Option<i64>,
        entry_id: Option<i64>,
        now: i64,
    ) -> Result<()> {
        let is_image = extension(&self.name)
            .is_some_and(|e| config::INBOX_IMAGE_EXTENSIONS.contains(&e.as_str()));
        connection.execute(
            "INSERT INTO inbox_items (kind, name, stored_name, source, project_id, entry_id,
                                      created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                if is_image { "image" } else { "file" },
                &self.name,
                &self.stored_name,
                source.key(),
                project_id,
                entry_id,
                now,
            ),
        )?;
        Ok(())
    }
}

/// Files that no item uses. Only useful while nothing is being added.
fn unused(connection: &Connection, data_dir: &Path) -> Result<Vec<Stored>> {
    let used = connection
        .prepare("SELECT stored_name FROM inbox_items WHERE stored_name IS NOT NULL")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<HashSet<String>>>()?;
    let folder = folder(data_dir);
    let mut unused = Vec::new();
    if !folder.exists() {
        return Ok(unused);
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // Logbook's own names are always readable text.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !used.contains(&name) && entry.file_type()?.is_file() {
            unused.push(Stored {
                name: name.clone(),
                stored_name: name,
                path: entry.path(),
            });
        }
    }
    Ok(unused)
}

pub fn remove_unused(connection: &Connection, data_dir: &Path) -> Result<()> {
    unused(connection, data_dir)?
        .iter()
        .for_each(Stored::discard);
    Ok(())
}

/// Puts files back in the inbox that the database doesn't know. Their original
/// names are lost.
pub fn adopt_unused(connection: &Connection, data_dir: &Path, now: i64) -> Result<()> {
    for file in unused(connection, data_dir)? {
        file.add(connection, Source::Drop, None, None, now)?;
    }
    Ok(())
}

/// Adds a stored file, or removes the copy again if that fails.
pub fn add_file(
    db: &Db,
    stored: &Stored,
    source: Source,
    project_id: Option<i64>,
    entry_id: Option<i64>,
    now: i64,
) -> Result<()> {
    let added = db.with(|connection| stored.add(connection, source, project_id, entry_id, now));
    if added.is_err() {
        stored.discard();
    }
    added
}

pub fn add_text(
    connection: &Connection,
    text: &str,
    project_id: Option<i64>,
    now: i64,
) -> Result<()> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::InvalidInput("There is no text to add.".into()));
    }
    if text.chars().count() > config::INBOX_TEXT_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "That text is longer than {} characters. Save it as a file and drop it here.",
            config::INBOX_TEXT_LENGTH
        )));
    }
    connection.execute(
        "INSERT INTO inbox_items (kind, text, source, project_id, created_at)
         VALUES ('text', ?1, 'paste', ?2, ?3)",
        (text, project_id, now),
    )?;
    Ok(())
}

pub fn set_project(connection: &Connection, id: i64, project_id: Option<i64>) -> Result<()> {
    connection.execute(
        // An entry and an idea are about one project.
        "UPDATE inbox_items
         SET entry_id = iif(project_id IS ?2, entry_id, NULL),
             plan_id = iif(project_id IS ?2, plan_id, NULL), project_id = ?2 WHERE id = ?1",
        (id, project_id),
    )?;
    Ok(())
}

pub fn set_note(connection: &Connection, id: i64, note: &str) -> Result<()> {
    let note = clip(note.trim(), config::CARD_LINE_LENGTH);
    connection.execute("UPDATE inbox_items SET note = ?2 WHERE id = ?1", (id, note))?;
    Ok(())
}

/// Deletes an item and Logbook's copy of its file.
pub fn delete(connection: &Connection, data_dir: &Path, id: i64) -> Result<()> {
    let path = stored_path(connection, data_dir, id)?;
    connection.execute("DELETE FROM inbox_items WHERE id = ?1", [id])?;
    match path.map(fs::remove_file) {
        Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Logbook's copy of an item's file. `None` for text.
pub fn stored_path(connection: &Connection, data_dir: &Path, id: i64) -> Result<Option<PathBuf>> {
    let name: Option<Option<String>> = connection
        .query_row(
            "SELECT stored_name FROM inbox_items WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(name.flatten().map(|name| folder(data_dir).join(name)))
}

pub fn unsorted_count(connection: &Connection) -> Result<u32> {
    Ok(connection.query_row(
        "SELECT count(*) FROM inbox_items WHERE project_id IS NULL",
        [],
        |row| row.get(0),
    )?)
}

pub fn load(connection: &Connection, data_dir: &Path, problem: Option<String>) -> Result<Inbox> {
    let mut unsorted = items(connection, data_dir, "project_id IS NULL", None)?;
    let projects = names(connection)?;
    for item in &mut unsorted {
        item.suggested_id = match suggest(&projects, item) {
            Some(id) => Some(id),
            None => working_on(connection, item.at)?,
        };
    }
    Ok(Inbox {
        unsorted,
        sorted: items(connection, data_dir, "project_id IS NOT NULL", None)?,
        problem,
    })
}

pub fn of_project(
    connection: &Connection,
    data_dir: &Path,
    project_id: i64,
) -> Result<Vec<InboxItem>> {
    items(connection, data_dir, "project_id = ?2", Some(project_id))
}

/// The pictures and files of each of the project's entries.
pub fn of_entries(
    connection: &Connection,
    data_dir: &Path,
    project_id: i64,
) -> Result<HashMap<i32, Vec<InboxItem>>> {
    grouped(connection, data_dir, "entry_id", project_id)
}

/// What each of the project's ideas was made from.
pub fn of_plan(
    connection: &Connection,
    data_dir: &Path,
    project_id: i64,
) -> Result<HashMap<i32, Vec<InboxItem>>> {
    grouped(connection, data_dir, "plan_id", project_id)
}

/// `owner` is always one of the fixed names above.
fn grouped(
    connection: &Connection,
    data_dir: &Path,
    owner: &str,
    project_id: i64,
) -> Result<HashMap<i32, Vec<InboxItem>>> {
    let folder = folder(data_dir);
    let mut found: HashMap<i32, Vec<InboxItem>> = HashMap::new();
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS}, {owner} FROM inbox_items
         WHERE {owner} IS NOT NULL AND project_id = ?1 ORDER BY id"
    ))?;
    let rows = statement.query_map([project_id], |row| Ok((row.get(10)?, item(row, &folder)?)))?;
    for row in rows {
        let (entry, item) = row?;
        found.entry(entry).or_default().push(item);
    }
    Ok(found)
}

const COLUMNS: &str = "id, kind, name, stored_name, text, note, source, created_at, project_id,
     plan_id IS NOT NULL";

fn item(row: &Row, folder: &Path) -> rusqlite::Result<InboxItem> {
    let stored_name: Option<String> = row.get(3)?;
    Ok(InboxItem {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        path: stored_name.map(|name| folder.join(name).display().to_string()),
        text: row.get(4)?,
        note: row.get(5)?,
        source: row.get(6)?,
        at: row.get(7)?,
        project_id: row.get(8)?,
        planned: row.get(9)?,
        suggested_id: None,
    })
}

/// `filter` is always one of the fixed texts above.
fn items(
    connection: &Connection,
    data_dir: &Path,
    filter: &str,
    project_id: Option<i64>,
) -> Result<Vec<InboxItem>> {
    let folder = folder(data_dir);
    // `?2 IS ?2` is always true; it lets every filter take the same parameters.
    Ok(connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS}
             FROM inbox_items WHERE {filter} AND ?2 IS ?2
             ORDER BY created_at DESC, id DESC LIMIT ?1"
        ))?
        .query_map((config::INBOX_SHOWN, project_id), |row| item(row, &folder))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Projects that can be suggested, the likeliest first.
fn names(connection: &Connection) -> Result<Vec<(i32, Vec<String>)>> {
    Ok(connection
        .prepare_cached(
            "SELECT id, name FROM projects WHERE status <> 'done'
             ORDER BY status <> 'active', id DESC",
        )?
        .query_map([], |row| {
            let name: String = row.get(1)?;
            Ok((row.get(0)?, words(&name)))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The project whose name is in the file name, text or note: all of it, or
/// else the most words of it.
// FUTURE: let the AI suggest one when no name matches.
fn suggest(projects: &[(i32, Vec<String>)], item: &InboxItem) -> Option<i32> {
    let text = item.text.as_deref().unwrap_or_default();
    let found = words(&format!("{} {} {text}", item.name, item.note));
    let mut best = (0, None);
    for (id, name) in projects {
        let whole = name.iter().map(String::len).sum::<usize>() >= 3
            && found.windows(name.len().max(1)).any(|part| part == name);
        let score = if whole {
            usize::MAX
        } else {
            // Short words ("my", "app") say nothing about the project.
            name.iter()
                .filter(|word| word.chars().count() >= 4 && found.contains(word))
                .count()
        };
        if score > best.0 {
            best = (score, Some(*id));
        }
    }
    best.1
}

/// The project that was worked on at that time.
fn working_on(connection: &Connection, at: i64) -> Result<Option<i32>> {
    Ok(connection
        .prepare_cached(
            "SELECT project_id FROM sessions JOIN projects ON projects.id = project_id
             WHERE ?1 BETWEEN start_ts AND end_ts AND status <> 'done'
             ORDER BY timed DESC, start_ts DESC LIMIT 1",
        )?
        .query_row([at], |row| row.get(0))
        .optional()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn with_db(check: impl FnOnce(&Db, &Path)) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("logbook.db"));
        db.with(|c| {
            c.execute_batch(
                "INSERT INTO projects (id, name, color, created_at, status)
                 VALUES (1, 'Atlas', '', 0, 'active'), (2, 'Beacon API', '', 0, 'frozen'),
                        (3, 'Old thing', '', 0, 'done');",
            )?;
            Ok(())
        })
        .unwrap();
        check(&db, dir.path());
    }

    fn inbox(db: &Db, data_dir: &Path) -> Inbox {
        db.with(|c| load(c, data_dir, None)).unwrap()
    }

    #[test]
    fn a_file_is_copied_and_the_original_stays() {
        with_db(|db, data| {
            let original = data.join("Shot.PNG");
            fs::write(&original, "pixels").unwrap();
            for _ in 0..2 {
                let stored = copy(data, &original).unwrap();
                add_file(db, &stored, Source::Drop, Some(1), None, 5).unwrap();
            }
            let items = inbox(db, data).sorted;
            assert_eq!(items.len(), 2);
            assert_ne!(items[0].path, items[1].path);
            let item = &items[0];
            assert_eq!(
                (item.kind.as_str(), item.name.as_str()),
                ("image", "Shot.PNG")
            );
            let copy = item.path.clone().unwrap();
            assert_eq!(fs::read_to_string(&copy).unwrap(), "pixels");

            db.with(|c| delete(c, data, item.id.into())).unwrap();
            assert!(!Path::new(&copy).exists());
            assert!(original.exists());
            assert_eq!(inbox(db, data).sorted.len(), 1);
        });
    }

    #[test]
    fn what_cannot_be_added_leaves_nothing_behind() {
        with_db(|db, data| {
            assert!(copy(data, data).is_err(), "a folder");
            assert!(copy(data, &data.join("missing.png")).is_err());
            let endless = io::repeat(0);
            let error = store(data, "big.mov", endless).err().unwrap().to_string();
            assert_eq!(error, "“big.mov” is larger than 100 MB.");
            let stored = store(data, "x.png", io::empty()).unwrap();
            let no_such_project = Some(99);
            assert!(add_file(db, &stored, Source::Paste, no_such_project, None, 0).is_err());
            assert_eq!(fs::read_dir(folder(data)).unwrap().count(), 0);
            assert!(db.with(|c| add_text(c, " \n ", None, 0)).is_err());
        });
    }

    #[test]
    fn a_hostile_file_name_stays_in_the_folder() {
        with_db(|_, data| {
            for name in ["../../evil.png", "a.b/c", "x.p:g", "..", "CON"] {
                let stored = store(data, name, io::empty()).unwrap();
                assert_eq!(stored.path.parent().unwrap(), folder(data));
            }
        });
    }

    #[test]
    fn suggests_a_project_by_name_and_then_by_time() {
        with_db(|db, data| {
            db.with(|c| {
                c.execute_batch(
                    "INSERT INTO sessions (project_id, start_ts, end_ts, commits)
                     VALUES (1, 1000, 2000, 1);",
                )?;
                for text in [
                    "the ATLAS, login screen",
                    "beacon_api-error",
                    "a beacon in the dark",
                    "atlases and an old thing",
                    "only an api",
                ] {
                    add_text(c, text, None, 0)?;
                }
                add_text(c, "nothing known", None, 1500)
            })
            .unwrap();
            let mut items = inbox(db, data).unsorted;
            items.sort_by_key(|item| item.id);
            let suggested: Vec<_> = items.iter().map(|item| item.suggested_id).collect();
            assert_eq!(suggested, [Some(1), Some(2), Some(2), None, None, Some(1)]);
        });
    }

    #[test]
    fn deleting_a_project_puts_its_items_back() {
        with_db(|db, data| {
            db.with(|c| {
                add_text(c, "keep me", Some(1), 0)?;
                assert_eq!(unsorted_count(c)?, 0);
                c.execute("DELETE FROM projects WHERE id = 1", [])?;
                assert_eq!(unsorted_count(c)?, 1);
                Ok(())
            })
            .unwrap();
            assert_eq!(inbox(db, data).unsorted[0].text.as_deref(), Some("keep me"));
        });
    }
}
