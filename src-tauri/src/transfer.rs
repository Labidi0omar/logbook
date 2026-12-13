//! Export and import. An export is a zip file with everything from the database
//! as JSON, and the files in the inbox.
//!
//! An import builds a complete new database next to the current one. It takes
//! its place when Logbook starts again, before anything else uses it. Until
//! then, nothing the user has is touched.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{params_from_iter, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::{self, Db};
use crate::error::{AppError, Result};
use crate::inbox::{self, Stored};
use crate::settings::Settings;
use crate::{backup, config};

/// Everything that can't be worked out again. A table comes after the ones it
/// refers to.
const TABLES: [&str; 16] = [
    "settings",
    "goals",
    "goal_items",
    "projects",
    "repos",
    "commits",
    "work_entries",
    "chats",
    "timers",
    "cards",
    "ai_calls",
    "ai_blocks",
    "plan_items",
    "inbox_items",
    "watched_files",
    "stuck_events",
];
const APP: &str = "logbook";
const DATA_FILE: &str = "logbook.json";
const INBOX_PREFIX: &str = "inbox/";
/// The new database while it is made, and once it is complete.
const UNFINISHED: &str = "import-unfinished.db";
const READY: &str = "import.db";
/// Exists if the old inbox files were saved and can be removed after the import.
const FILES_SAVED: &str = "import-files-saved";

type Row = Map<String, Value>;

#[derive(Serialize, Deserialize)]
struct Data {
    app: String,
    /// How many migrations the tables went through.
    schema: usize,
    made_at: i64,
    tables: BTreeMap<String, Vec<Row>>,
}

/// What is in a file, to show before it replaces everything.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ImportPreview {
    pub path: String,
    #[ts(type = "number")]
    pub made_at: i64,
    pub projects: u32,
    pub commits: u32,
    pub notes: u32,
    pub goals: u32,
    pub inbox_items: u32,
    /// Backups only hold the database.
    pub has_files: bool,
}

/// Returns how many inbox files were missing and couldn't be added.
pub fn export(db: &Db, data_dir: &Path, target: &Path) -> Result<u32> {
    let data = db.with(|connection| dump(connection, Local::now().timestamp()))?;
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = write_zip(&data, data_dir, &part).and_then(|missing| {
        fs::rename(&part, target)?;
        Ok(missing)
    });
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

fn write_zip(data: &Data, data_dir: &Path, target: &Path) -> Result<u32> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(target)?));
    let options = SimpleFileOptions::default();
    zip.start_file(
        DATA_FILE,
        options.compression_method(CompressionMethod::Deflated),
    )?;
    serde_json::to_writer_pretty(&mut zip, data)?;

    let mut missing = 0;
    for name in data.rows("inbox_items").iter().filter_map(stored_name) {
        let Ok(mut file) = File::open(inbox::folder(data_dir).join(name)) else {
            missing += 1;
            continue;
        };
        // Pictures don't get smaller, and most files are pictures.
        zip.start_file(
            format!("{INBOX_PREFIX}{name}"),
            options.compression_method(CompressionMethod::Stored),
        )?;
        io::copy(&mut file, &mut zip)?;
    }
    zip.finish()?.flush()?;
    Ok(missing)
}

fn stored_name(item: &Row) -> Option<&str> {
    item.get("stored_name")?.as_str()
}

impl Data {
    fn rows(&self, table: &str) -> &[Row] {
        self.tables.get(table).map_or(&[], Vec::as_slice)
    }

    fn count(&self, table: &str) -> u32 {
        u32::try_from(self.rows(table).len()).unwrap_or(u32::MAX)
    }
}

fn dump(connection: &Connection, made_at: i64) -> Result<Data> {
    let mut tables = BTreeMap::new();
    for table in TABLES {
        // A backup from an older version may not have it.
        let columns = columns(connection, table)?;
        if columns.is_empty() {
            continue;
        }
        let rows = connection
            .prepare(&format!("SELECT {} FROM {table}", columns.join(", ")))?
            .query_map([], |row| {
                let mut fields = Row::new();
                for (index, column) in columns.iter().enumerate() {
                    let value = match row.get_ref(index)? {
                        ValueRef::Integer(number) => number.into(),
                        ValueRef::Text(_) => row.get::<_, String>(index)?.into(),
                        // There are no other types in these tables.
                        _ => Value::Null,
                    };
                    fields.insert(column.clone(), value);
                }
                Ok(fields)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tables.insert(table.to_owned(), rows);
    }
    Ok(Data {
        app: APP.into(),
        schema: db::version(connection)?,
        made_at,
        tables,
    })
}

/// Empty if there is no such table.
fn columns(connection: &Connection, table: &str) -> Result<Vec<String>> {
    Ok(connection
        .prepare("SELECT name FROM pragma_table_info(?1)")?
        .query_map([table], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// An export or a daily backup.
struct Source {
    data: Data,
    files: Option<ZipArchive<BufReader<File>>>,
}

fn read(path: &Path) -> Result<Source> {
    let mut start = Vec::new();
    File::open(path)?.take(16).read_to_end(&mut start)?;
    let source = if start.starts_with(b"PK") {
        read_zip(path)?
    } else if start.starts_with(b"SQLite format 3") {
        read_database(path)?
    } else {
        return Err(not_ours());
    };
    let found = source.data.schema;
    let known = db::latest_version();
    if found > known {
        return Err(AppError::SchemaTooNew { found, known });
    }
    if found == 0 || source.data.app != APP {
        return Err(not_ours());
    }
    Ok(source)
}

fn read_zip(path: &Path) -> Result<Source> {
    let mut files = ZipArchive::new(BufReader::new(File::open(path)?))?;
    let data = match files.by_name(DATA_FILE) {
        Ok(file) => serde_json::from_reader(BufReader::new(file.take(config::IMPORT_MAX_BYTES)))
            .map_err(damaged)?,
        Err(ZipError::FileNotFound) => return Err(not_ours()),
        Err(error) => return Err(error.into()),
    };
    Ok(Source {
        data,
        files: Some(files),
    })
}

fn read_database(path: &Path) -> Result<Source> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if columns(&connection, "settings")?.is_empty() {
        return Err(not_ours());
    }
    let made_at = fs::metadata(path)?.modified()?;
    let made_at = chrono::DateTime::<Local>::from(made_at).timestamp();
    Ok(Source {
        data: dump(&connection, made_at)?,
        files: None,
    })
}

fn not_ours() -> AppError {
    AppError::InvalidInput("That isn't an export or backup from Logbook.".into())
}

fn damaged(error: impl std::fmt::Display) -> AppError {
    AppError::InvalidInput(format!("That file is damaged: {error}"))
}

pub fn preview(path: &Path) -> Result<ImportPreview> {
    let Source { data, files } = read(path)?;
    Ok(ImportPreview {
        path: path.display().to_string(),
        made_at: data.made_at,
        projects: data.count("projects"),
        commits: data.count("commits"),
        notes: data.count("cards"),
        goals: data.count("goals"),
        inbox_items: data.count("inbox_items"),
        has_files: files.is_some(),
    })
}

/// Prepares everything. Logbook has to start again for it to take effect.
pub fn prepare(db: &Db, data_dir: &Path, path: &Path) -> Result<()> {
    let mut source = read(path)?;
    let files_saved = save_current(db, data_dir)?;
    let mut stored = Vec::new();
    let result = add_files(&mut source, data_dir, &mut stored)
        .and_then(|()| build(&source.data, data_dir))
        .and_then(|()| {
            if files_saved {
                File::create(data_dir.join(FILES_SAVED))?;
            }
            fs::rename(data_dir.join(UNFINISHED), data_dir.join(READY))?;
            Ok(())
        });
    if result.is_err() {
        stored.iter().for_each(Stored::discard);
        let _ = fs::remove_file(data_dir.join(UNFINISHED));
        let _ = fs::remove_file(data_dir.join(FILES_SAVED));
    }
    result
}

/// So that an import can be undone, by importing this file. Returns whether the
/// inbox files are in it.
fn save_current(db: &Db, data_dir: &Path) -> Result<bool> {
    let folder = backup::folder(data_dir);
    fs::create_dir_all(&folder)?;
    let time = Local::now().format("%Y-%m-%d-%H%M%S");
    let target = folder.join(format!("{}{time}", config::BEFORE_IMPORT_PREFIX));
    let files_saved = match export(db, data_dir, &target.with_extension("zip")) {
        Ok(_) => true,
        // It can't be read, and importing a backup is how to repair that.
        Err(AppError::DatabaseUnavailable(_) | AppError::Database(_)) => {
            let database = data_dir.join(config::DATABASE_FILE);
            if database.exists() {
                fs::copy(database, target.with_extension("db"))?;
            }
            false
        }
        Err(error) => return Err(error),
    };
    backup::keep_latest(
        &folder,
        config::BEFORE_IMPORT_PREFIX,
        config::BEFORE_IMPORT_KEPT,
    )?;
    Ok(files_saved)
}

/// Copies the files into the inbox, next to the current ones. They keep their
/// names if they can, so that older backups still find them.
fn add_files(source: &mut Source, data_dir: &Path, stored: &mut Vec<Stored>) -> Result<()> {
    let Some(items) = source.data.tables.get_mut("inbox_items") else {
        return Ok(());
    };
    for item in items {
        let Some(old_name) = stored_name(item).map(str::to_owned) else {
            continue;
        };
        let found = match &mut source.files {
            Some(files) => match files.by_name(&format!("{INBOX_PREFIX}{old_name}")) {
                Ok(file) => Some(file),
                Err(ZipError::FileNotFound) => None,
                Err(error) => return Err(error.into()),
            },
            None => None,
        };
        let new_name = match found {
            Some(file) => {
                let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
                let mut copy = inbox::store(data_dir, name, file)?;
                if is_plain(&old_name) && copy.rename(&old_name)? {
                    // Not if it was there before: a failed import must leave it.
                    if copy.stored_name() == old_name {
                        stored.push(copy);
                    }
                    continue;
                }
                let new_name = copy.stored_name().to_owned();
                stored.push(copy);
                new_name
            }
            // It may still be in the inbox folder. This name becomes a path
            // later, so it must not lead anywhere else.
            None if is_plain(&old_name) => continue,
            None => "missing".into(),
        };
        item.insert("stored_name".into(), new_name.into());
    }
    Ok(())
}

fn is_plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

/// Starts from the tables as they were when the file was made, and brings them
/// up to date like those of any older version.
fn build(data: &Data, data_dir: &Path) -> Result<()> {
    let path = data_dir.join(UNFINISHED);
    if path.exists() {
        fs::remove_file(&path)?;
    }
    let mut connection = Connection::open(&path)?;
    connection.pragma_update(None, "foreign_keys", true)?;
    db::migrate_to(&mut connection, data.schema)?;
    let transaction = connection.transaction()?;
    for table in TABLES {
        // The names come from here and never from the file.
        let columns = columns(&transaction, table)?;
        for row in data.rows(table) {
            insert(&transaction, table, &columns, row)?;
        }
    }
    transaction.commit().map_err(damaged)?;
    db::migrate_to(&mut connection, db::latest_version())?;
    leave_own_folder(&connection, data_dir)?;
    connection.close().map_err(|(_, error)| error)?;
    Ok(())
}

fn insert(connection: &Connection, table: &str, columns: &[String], row: &Row) -> Result<()> {
    let mut names = Vec::new();
    let mut values = Vec::new();
    for column in columns {
        let value = match row.get(column) {
            None => continue,
            Some(Value::Null) => Sql::Null,
            Some(Value::String(text)) => Sql::Text(text.clone()),
            Some(Value::Number(number)) => Sql::Integer(
                number
                    .as_i64()
                    .ok_or_else(|| damaged(format!("{number} in {table}")))?,
            ),
            Some(other) => return Err(damaged(format!("{other} in {table}"))),
        };
        names.push(column.as_str());
        values.push(value);
    }
    if names.is_empty() {
        return Err(damaged(format!("an empty row in {table}")));
    }
    let marks = vec!["?"; names.len()].join(", ");
    connection
        .prepare_cached(&format!(
            "INSERT INTO {table} ({}) VALUES ({marks})",
            names.join(", ")
        ))?
        .execute(params_from_iter(values))
        .map_err(damaged)?;
    Ok(())
}

/// Watching Logbook's own folder would copy every file again and again. The
/// export may come from a computer where this was an ordinary folder.
fn leave_own_folder(connection: &Connection, data_dir: &Path) -> Result<()> {
    let watched = Settings::load(connection)?.inbox_folder;
    if watched.is_empty() {
        return Ok(());
    }
    let own = dunce::canonicalize(data_dir)?;
    if dunce::canonicalize(watched).is_ok_and(|watched| watched.starts_with(own)) {
        connection.execute("DELETE FROM settings WHERE key = 'inbox_folder'", [])?;
    }
    Ok(())
}

/// Puts an import in place, if there is one. Only call this before the database
/// is opened, and `clean_up` after that.
pub fn finish(data_dir: &Path) -> Option<Result<()>> {
    let ready = data_dir.join(READY);
    if !ready.exists() {
        return None;
    }
    let result = replace_database(data_dir, &ready);
    if result.is_err() {
        // Trying again at a later start would undo the work since.
        let _ = fs::remove_file(&ready);
    }
    Some(result)
}

/// Sorts out the files in the inbox that the new database doesn't know.
pub fn clean_up(connection: &Connection, data_dir: &Path) -> Result<()> {
    let marker = data_dir.join(FILES_SAVED);
    if marker.exists() {
        inbox::remove_unused(connection, data_dir)?;
        fs::remove_file(marker)?;
        Ok(())
    } else {
        // The old database was damaged, so this is the only copy.
        inbox::adopt_unused(connection, data_dir, Local::now().timestamp())
    }
}

fn replace_database(data_dir: &Path, ready: &Path) -> Result<()> {
    let database = data_dir.join(config::DATABASE_FILE);
    if database.exists() {
        // Moves what SQLite keeps in a second file into the main one, so
        // removing that file loses nothing. A damaged database can't do this.
        let _ = Connection::open(&database)
            .and_then(|old| old.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())));
    }
    // Left behind, SQLite would apply them to the new database.
    for suffix in ["-wal", "-shm"] {
        let file = data_dir.join(format!("{}{suffix}", config::DATABASE_FILE));
        if file.exists() {
            fs::remove_file(file)?;
        }
    }
    fs::rename(ready, database)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct Home {
        dir: tempfile::TempDir,
        db: Db,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Db::open(&dir.path().join(config::DATABASE_FILE));
            Self { dir, db }
        }

        fn path(&self) -> &Path {
            self.dir.path()
        }

        fn filled() -> Self {
            let home = Self::new();
            let picture = inbox::store(home.path(), "Ünï shot.png", &b"picture"[..]).unwrap();
            home.db
                .with(|c| {
                    c.execute_batch(
                        "INSERT INTO goals VALUES (3, 'Goal \"x\"', '2026-06-10', 5);
                         INSERT INTO goal_items VALUES (1, 3, 'item', 1, NULL);
                         INSERT INTO projects (id, name, color, created_at, goal_id, allow_ai)
                         VALUES (7, 'Атлас', '#fff', 1, 3, 1);
                         INSERT INTO repos (id, project_id, path) VALUES (2, 7, 'C:\\x\\y');
                         INSERT INTO commits VALUES ('abc', 2, 900, 'a@b', 'Fix' || char(10) || 'it',
                                                     1, 2, 3, 0);
                         INSERT INTO work_entries VALUES
                             (9, 7, 'claude', 's', 'Login', 'works', 'x', '', '', 'n', 1, 2);
                         INSERT INTO chats VALUES
                             (4, 7, 's', '2026-01-05', 'T', 'C:\\x', '[]', '[\"a\"]', 1, 2, 1,
                              '[[1,2]]');
                         INSERT INTO timers VALUES (1, 7, 100, 200, 300);
                         INSERT INTO cards (id, project_id, session_start, session_end, next)
                         VALUES (9, 7, 1, 2, 'zebra');
                         INSERT INTO stuck_events VALUES (1, 7, 44);
                         INSERT INTO plan_items (id, project_id, title, note, kind, stage,
                                                 stage_at, created_at) VALUES
                             (5, 7, 'Recap', 'n', 'cool', 'idea', 3, 3);
                         INSERT INTO settings VALUES ('theme', '\"dark\"');",
                    )?;
                    picture.add(c, inbox::Source::Drop, Some(7), Some(9), 50)?;
                    inbox::add_text(c, "a note", None, 60)?;
                    Ok(())
                })
                .unwrap();
            home
        }

        fn tables(&self) -> BTreeMap<String, Vec<Row>> {
            self.db.with(|c| dump(c, 0)).unwrap().tables
        }

        fn import(self, file: &Path) -> Self {
            prepare(&self.db, self.path(), file).unwrap();
            self.restart()
        }

        fn restart(self) -> Self {
            let Self { dir, db } = self;
            drop(db);
            finish(dir.path()).unwrap().unwrap();
            let db = Db::open(&dir.path().join(config::DATABASE_FILE));
            db.with(|c| clean_up(c, dir.path())).unwrap();
            Self { dir, db }
        }

        fn picture(&self) -> Vec<u8> {
            let path = self
                .db
                .with(|c| inbox::stored_path(c, self.path(), 1))
                .unwrap();
            fs::read(path.unwrap()).unwrap()
        }
    }

    /// Files get new names, so those can't be compared.
    fn without_names(mut tables: BTreeMap<String, Vec<Row>>) -> BTreeMap<String, Vec<Row>> {
        for item in tables.get_mut("inbox_items").unwrap() {
            item.remove("stored_name");
        }
        tables
    }

    #[test]
    fn every_table_is_exported_or_can_be_worked_out_again() {
        let home = Home::new();
        let all: BTreeSet<String> = home
            .db
            .with(|c| {
                Ok(c.prepare(
                    "SELECT name FROM sqlite_schema
                     WHERE type = 'table' AND name NOT LIKE 'search%'",
                )?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?)
            })
            .unwrap();
        let known: BTreeSet<String> = TABLES
            .into_iter()
            .chain(["sessions", "daily_stats", "daily_totals", "chat_files"])
            .map(String::from)
            .collect();
        assert_eq!(all, known);
    }

    #[test]
    fn an_export_comes_back_complete_and_replaces_what_was_there() {
        let source = Home::filled();
        let file = source.path().join("export.zip");
        assert_eq!(export(&source.db, source.path(), &file).unwrap(), 0);
        let preview = preview(&file).unwrap();
        assert_eq!(
            (preview.projects, preview.commits, preview.notes),
            (1, 1, 1)
        );
        assert_eq!((preview.goals, preview.inbox_items), (1, 2));

        let target = Home::new();
        let old = inbox::store(target.path(), "old.png", &b"old"[..]).unwrap();
        target
            .db
            .with(|c| old.add(c, inbox::Source::Drop, None, None, 1))
            .unwrap();
        let target = target.import(&file);
        assert_eq!(
            without_names(target.tables()),
            without_names(source.tables())
        );
        assert_eq!(target.picture(), b"picture");
        let files = fs::read_dir(inbox::folder(target.path())).unwrap().count();
        assert_eq!(files, 1, "the old picture is gone");
        // The search index isn't in the file, and is there again.
        let found = target.db.with(|c| crate::search::find(c, "zebra")).unwrap();
        assert_eq!(found.cards.len(), 1);

        // And the import can be undone.
        let folder = backup::folder(target.path());
        let before = fs::read_dir(folder).unwrap().next().unwrap().unwrap();
        let target = target.import(&before.path());
        assert_eq!(target.tables()["projects"].len(), 0);
        assert_eq!(target.picture(), b"old");
    }

    #[test]
    fn nothing_changes_before_the_restart_or_when_it_fails() {
        let home = Home::filled();
        let before = home.tables();
        let bad = home.path().join("bad.zip");

        for (text, reason) in [
            (
                r#"{"app":"logbook","schema":99,"made_at":0,"tables":{}}"#,
                "newer version",
            ),
            (
                r#"{"app":"other","schema":7,"made_at":0,"tables":{}}"#,
                "isn't an export",
            ),
            (r#"{"app":"logbook","schema":7"#, "damaged"),
            (
                r#"{"app":"logbook","schema":7,"made_at":0,"tables":{"repos":
                    [{"id":1,"project_id":5,"path":"x"}]}}"#,
                "damaged",
            ),
            (
                r#"{"app":"logbook","schema":7,"made_at":0,"tables":{"goals":[{"id":1.5}]}}"#,
                "damaged",
            ),
        ] {
            let mut zip = ZipWriter::new(File::create(&bad).unwrap());
            zip.start_file(DATA_FILE, SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            zip.finish().unwrap();
            let error = prepare(&home.db, home.path(), &bad).unwrap_err();
            assert!(error.to_string().contains(reason), "{error}");
        }
        fs::write(&bad, "some text").unwrap();
        assert!(prepare(&home.db, home.path(), &bad).is_err());

        assert!(finish(home.path()).is_none());
        assert_eq!(home.tables(), before);
        assert!(!home.path().join(UNFINISHED).exists());
        assert_eq!(home.picture(), b"picture");
    }

    #[test]
    fn inbox_files_keep_their_names_unless_another_file_has_it() {
        let home = Home::filled();
        let file = home.path().join("export.zip");
        export(&home.db, home.path(), &file).unwrap();
        let name = |home: &Home| {
            let tables = home.tables();
            stored_name(&tables["inbox_items"][0]).unwrap().to_owned()
        };
        let original = name(&home);

        // It is still there, it is gone, or something else took its name.
        let home = home.import(&file);
        assert_eq!(name(&home), original);
        fs::remove_file(inbox::folder(home.path()).join(&original)).unwrap();
        let home = home.import(&file);
        assert_eq!(name(&home), original);
        fs::write(inbox::folder(home.path()).join(&original), "other").unwrap();
        let home = home.import(&file);
        assert_ne!(name(&home), original);
        assert_eq!(home.picture(), b"picture");
    }

    #[test]
    fn a_backup_repairs_a_damaged_database() {
        let home = Home::filled();
        let before = home.tables();
        let copy = home.path().join("copy.db");
        home.db
            .with(|c| Ok(c.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])?))
            .unwrap();
        // Added after the backup, so only the folder still knows it.
        inbox::store(home.path(), "later.png", &b"later"[..]).unwrap();
        let Home { dir, db } = home;
        drop(db);
        let path = dir.path().join(config::DATABASE_FILE);
        fs::write(&path, "not a database".repeat(500)).unwrap();
        let home = Home {
            db: Db::open(&path),
            dir,
        };
        assert!(home.db.with(|_| Ok(())).is_err());
        assert!(!preview(&copy).unwrap().has_files);
        let home = home.import(&copy);
        let mut after = home.tables();
        let rescued = after.get_mut("inbox_items").unwrap().pop().unwrap();
        assert_eq!(after, before);
        assert_eq!(home.picture(), b"picture", "it was still in the inbox");
        let rescued = inbox::folder(home.path()).join(stored_name(&rescued).unwrap());
        assert_eq!(fs::read(rescued).unwrap(), b"later");
    }

    #[test]
    fn data_from_an_older_version_is_brought_up_to_date() {
        let home = Home::new();
        let old = home.path().join("old.db");
        let mut connection = Connection::open(&old).unwrap();
        db::migrate_to(&mut connection, 2).unwrap();
        connection
            .execute_batch("INSERT INTO projects VALUES (1, 'old', '#fff', 5);")
            .unwrap();
        drop(connection);
        let home = home.import(&old);
        let tables = home.tables();
        assert_eq!(tables["projects"][0]["status"], "active");
        let version = home.db.with(|c| db::version(c)).unwrap();
        assert_eq!(version, db::latest_version());
    }

    #[test]
    fn a_file_cannot_point_outside_the_inbox() {
        for (name, plain) in [
            ("20260601-101010-123-1.png", true),
            ("../logbook.db", false),
            ("..", false),
            ("1\\..\\x", false),
            ("C:x", false),
            ("", false),
        ] {
            assert_eq!(is_plain(name), plain, "{name}");
        }
        let home = Home::filled();
        home.db
            .with(|c| {
                Ok(c.execute(
                    "UPDATE inbox_items SET stored_name = '../logbook.db' WHERE id = 1",
                    [],
                )?)
            })
            .unwrap();
        let copy = home.path().join("copy.db");
        home.db
            .with(|c| Ok(c.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])?))
            .unwrap();
        let home = home.import(&copy);
        assert_eq!(home.tables()["inbox_items"][0]["stored_name"], "missing");
    }

    #[test]
    fn logbooks_own_folder_is_never_watched() {
        let home = Home::new();
        let folder = home.path().join("inbox");
        fs::create_dir_all(&folder).unwrap();
        home.db
            .with(|c| {
                Settings {
                    inbox_folder: folder.display().to_string(),
                    ..Settings::default()
                }
                .save(c)
            })
            .unwrap();
        let file = home.path().join("export.zip");
        export(&home.db, home.path(), &file).unwrap();
        let home = home.import(&file);
        let settings = home.db.with(|c| Settings::load(c)).unwrap();
        assert_eq!(settings.inbox_folder, "");
    }
}
