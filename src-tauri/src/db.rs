use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{AppError, Result};

/// Applied in order. The position in this list is the schema version, so only
/// ever append: never edit, reorder or remove a migration that has shipped.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_settings.sql"),
    include_str!("../migrations/0002_projects.sql"),
    include_str!("../migrations/0003_sessions_and_cards.sql"),
    include_str!("../migrations/0004_project_status.sql"),
    include_str!("../migrations/0005_inbox.sql"),
    include_str!("../migrations/0006_stuck.sql"),
    include_str!("../migrations/0007_goals.sql"),
    include_str!("../migrations/0008_work_entries.sql"),
    include_str!("../migrations/0009_chat_time.sql"),
    include_str!("../migrations/0010_home.sql"),
    include_str!("../migrations/0011_plan.sql"),
    include_str!("../migrations/0012_to_test.sql"),
    include_str!("../migrations/0013_tag_chosen.sql"),
];

/// The app's database. It can be unavailable (locked folder, damaged file):
/// the window still opens and every call returns the reason.
pub struct Db(Mutex<std::result::Result<Connection, String>>);

impl Db {
    pub fn open(path: &Path) -> Self {
        Self(Mutex::new(open(path).map_err(|e| e.to_string())))
    }

    pub fn unavailable(reason: String) -> Self {
        Self(Mutex::new(Err(reason)))
    }

    pub fn with<T>(&self, work: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        // A panic elsewhere while holding the lock doesn't damage the connection:
        // SQLite rolls back the unfinished transaction.
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match guard.as_mut() {
            Ok(connection) => work(connection),
            Err(reason) => Err(AppError::DatabaseUnavailable(reason.clone())),
        }
    }
}

fn open(path: &Path) -> Result<Connection> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    migrate(&mut connection, MIGRATIONS)?;
    Ok(connection)
}

pub fn version(connection: &Connection) -> Result<usize> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

pub fn latest_version() -> usize {
    MIGRATIONS.len()
}

/// For an import: `version` is at most the latest one.
pub fn migrate_to(connection: &mut Connection, version: usize) -> Result<()> {
    migrate(connection, &MIGRATIONS[..version.min(MIGRATIONS.len())])
}

fn migrate(connection: &mut Connection, migrations: &[&str]) -> Result<()> {
    let done = version(connection)?;
    if done > migrations.len() {
        return Err(AppError::SchemaTooNew {
            found: done,
            known: migrations.len(),
        });
    }
    for (index, sql) in migrations.iter().enumerate().skip(done) {
        // Each migration and its version bump land together or not at all.
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", index + 1)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn version(connection: &Connection) -> usize {
        super::version(connection).unwrap()
    }

    #[test]
    fn creates_the_folder_and_reopens_without_migrating_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new folder").join("logbook.db");
        assert_eq!(version(&open(&path).unwrap()), MIGRATIONS.len());
        assert_eq!(version(&open(&path).unwrap()), MIGRATIONS.len());
    }

    #[test]
    fn older_data_keeps_the_latest_projects_active() {
        let active = |setting: &str| -> String {
            let mut c = Connection::open_in_memory().unwrap();
            migrate(&mut c, &MIGRATIONS[..3]).unwrap();
            c.execute_batch(&format!(
                "INSERT INTO projects (id, name, color, created_at)
                 VALUES (1, 'a', '', 0), (2, 'b', '', 0), (3, 'c', '', 0), (4, 'd', '', 0);
                 INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'a'), (2, 2, 'b');
                 INSERT INTO commits VALUES ('x', 1, 900, '', '', 0, 0, 0, 0),
                                            ('y', 2, 500, '', '', 0, 0, 0, 0);
                 {setting}"
            ))
            .unwrap();
            migrate(&mut c, &MIGRATIONS[..4]).unwrap();
            c.query_row(
                "SELECT group_concat(id) FROM
                 (SELECT id FROM projects WHERE status = 'active' ORDER BY id)",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(active(""), "1,2");
        let limit = |n| format!("INSERT INTO settings VALUES ('active_project_limit', '{n}');");
        assert_eq!(active(&limit("1")), "1");
        assert_eq!(active(&limit("3")), "1,2,4");
        assert_eq!(active(&limit("damaged")), "1");
    }

    #[test]
    fn a_failing_migration_leaves_the_previous_version_intact() {
        let mut connection = Connection::open_in_memory().unwrap();
        let broken = ["CREATE TABLE a (x);", "CREATE TABLE b (x); NOT SQL;"];
        assert!(migrate(&mut connection, &broken).is_err());
        assert_eq!(version(&connection), 1);
        assert!(connection.prepare("SELECT x FROM b").is_err());
        // The corrected migration then applies cleanly.
        migrate(&mut connection, &[broken[0], "CREATE TABLE b (x);"]).unwrap();
        assert_eq!(version(&connection), 2);
    }

    #[test]
    fn refuses_data_from_a_newer_version() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut connection, MIGRATIONS),
            Err(AppError::SchemaTooNew { found: 99, .. })
        ));
    }

    #[test]
    fn a_damaged_file_gives_a_reason_instead_of_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logbook.db");
        std::fs::write(&path, "this is not a database, just some text".repeat(50)).unwrap();
        let error = Db::open(&path).with(|_| Ok(())).unwrap_err();
        assert!(matches!(error, AppError::DatabaseUnavailable(_)));
        assert!(error.to_string().contains("not a database"), "{error}");
    }
}
