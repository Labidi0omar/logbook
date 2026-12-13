//! The folder through which an AI's session and the app talk to each other.
//!
//! An AI never opens the database: it writes its report as a file, and the app
//! takes it from there. So a report also arrives if Logbook isn't running, and
//! never gets in the way of an import or an update. The folder is in the user's
//! home and not with the other data, because Windows gives some programs (the
//! Claude app is one) a private copy of what they write to AppData.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::Local;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::days::Calendar;
use crate::db::Db;
use crate::entries::{self, Logged};
use crate::error::{AppError, Result};
use crate::scanner::{self, Scanner};
use crate::settings::Settings;
use crate::{config, connect, plan, projects, story};

#[derive(Debug, Clone)]
pub struct Bridge(PathBuf);

/// A repo that belongs to a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Linked {
    pub project: String,
    pub path: String,
    /// What the project has so far, so that an AI uses the same names.
    #[serde(default)]
    pub features: Vec<String>,
}

/// A repo that the user agreed to add, after their AI asked.
#[derive(Debug, Serialize, Deserialize)]
pub struct Addition {
    pub path: String,
    /// Of the project. One that exists already gets the repo.
    pub name: String,
}

/// What is known about one session of an AI.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Session {
    /// Its start, or its last report.
    pub since: i64,
    /// By folder.
    pub repos: BTreeMap<String, Seen>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Seen {
    /// The commit the files are compared with. Empty: there was none.
    pub base: String,
    /// Changes when a file does. See `agent::fingerprint`.
    pub files: String,
}

impl Bridge {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// The copy of Logbook that an AI starts.
    pub fn program(&self) -> PathBuf {
        let name = format!("logbook{}", std::env::consts::EXE_SUFFIX);
        self.0.join("bin").join(name)
    }

    fn projects(&self) -> PathBuf {
        self.0.join("projects.json")
    }

    fn outbox(&self) -> PathBuf {
        self.0.join("reports")
    }

    fn additions(&self) -> PathBuf {
        self.0.join("additions")
    }

    fn declined_file(&self) -> PathBuf {
        self.0.join("declined.json")
    }

    /// Where the files for "Fill in from the beginning" are.
    pub fn catch_up(&self) -> PathBuf {
        self.0.join(config::CATCH_UP_FOLDER)
    }

    fn sessions(&self) -> PathBuf {
        self.0.join("sessions")
    }

    fn session_file(&self, id: &str) -> PathBuf {
        let safe = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(80)
            .collect::<String>();
        self.sessions().join(format!("session-{safe}.json"))
    }

    /// Also the ones that the app still has to add.
    pub fn linked(&self) -> Vec<Linked> {
        let mut all: Vec<Linked> = read(&self.projects()).unwrap_or_default();
        for file in waiting(&self.additions()) {
            if let Some(Addition { path, name }) = read(&file) {
                if all.iter().all(|linked| linked.path != path) {
                    all.push(Linked {
                        project: name,
                        path,
                        features: Vec::new(),
                    });
                }
            }
        }
        all
    }

    pub fn add(&self, addition: &Addition) -> Result<()> {
        write(&self.additions().join(file_name()), addition)
    }

    /// The repos that the user doesn't want to add.
    pub fn declined(&self) -> Vec<String> {
        read(&self.declined_file()).unwrap_or_default()
    }

    pub fn set_declined(&self, path: &str, declined: bool) -> Result<()> {
        let mut all = self.declined();
        if all.iter().any(|known| known == path) == declined {
            return Ok(());
        }
        all.retain(|known| known != path);
        if declined {
            all.push(path.to_owned());
        }
        write(&self.declined_file(), &all)
    }

    pub fn session(&self, id: &str) -> Option<Session> {
        read(&self.session_file(id))
    }

    pub fn save_session(&self, id: &str, session: &Session) -> Result<()> {
        write(&self.session_file(id), session)
    }

    pub fn report(&self, logged: &Logged) -> Result<()> {
        write(&self.outbox().join(file_name()), logged)
    }
}

/// In this order the app takes the files.
fn file_name() -> String {
    format!(
        "{}-{}.json",
        Local::now().format("%Y%m%d%H%M%S%6f"),
        std::process::id()
    )
}

/// The files that the app still has to take, oldest first.
fn waiting(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension() == Some(OsStr::new("json")))
        .collect();
    files.sort();
    files
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Nobody ever sees a half-written file.
fn write(path: &Path, content: &impl Serialize) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension(format!("{}.part", std::process::id()));
    fs::write(&part, serde_json::to_vec_pretty(content)?)?;
    fs::rename(&part, path)?;
    Ok(())
}

pub fn start(app: &AppHandle, bridge: Bridge) -> Result<()> {
    app.manage(bridge.clone());
    let app = app.clone();
    std::thread::Builder::new()
        .name("reports".into())
        .spawn(move || {
            if let Err(error) = connect::refresh(&bridge) {
                eprintln!("Updating the connection to the AIs failed: {error}");
            }
            forget_old_sessions(&bridge);
            let db = app.state::<Db>();
            let mut published = None;
            loop {
                match exchange(&db, &bridge, &mut published) {
                    Ok(News { added, any }) => {
                        if added {
                            app.state::<Scanner>().scan_all();
                        }
                        if added || any {
                            scanner::announce(&app);
                        }
                    }
                    Err(error) => eprintln!("Taking reports failed: {error}"),
                }
                std::thread::sleep(config::BRIDGE_INTERVAL);
            }
        })?;
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
struct News {
    /// A repo was linked, so it has to be scanned.
    added: bool,
    /// There are new reports.
    any: bool,
}

fn exchange(db: &Db, bridge: &Bridge, published: &mut Option<Vec<Linked>>) -> Result<News> {
    let additions = waiting(&bridge.additions());
    let mut done = Vec::new();
    for file in additions {
        let added = read::<Addition>(&file)
            .ok_or_else(|| AppError::InvalidInput("It can't be read.".into()))
            .and_then(|addition| db.with(|connection| add(connection, &addition)));
        match added {
            Ok(()) => done.push(file),
            Err(error) => {
                // Kept, but not tried again.
                eprintln!("Adding a project failed: {error}");
                fs::rename(&file, file.with_extension("failed"))?;
            }
        }
    }
    let linked = db.with(|connection| linked(connection))?;
    if published.as_ref() != Some(&linked) {
        write(&bridge.projects(), &linked)?;
        *published = Some(linked);
    }
    // Only now, so that an AI finds each repo in one place or the other.
    for file in &done {
        fs::remove_file(file)?;
    }
    Ok(News {
        added: !done.is_empty(),
        any: db.with(|connection| take(connection, bridge))?,
    })
}

fn add(connection: &mut Connection, addition: &Addition) -> Result<()> {
    let path = PathBuf::from(&addition.path);
    if projects::owner(connection, &path)?.is_some() {
        return Ok(());
    }
    // Checked first, so that no empty project is left behind.
    git2::Repository::open(&path)?;
    let known: Option<i64> = connection
        .prepare("SELECT id, name FROM projects ORDER BY id")?
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .find(|(_, name)| name.to_lowercase() == addition.name.trim().to_lowercase())
        .map(|(id, _)| id);
    let project = match known {
        Some(id) => id,
        None => projects::create(connection, &addition.name, Local::now().timestamp())?.into(),
    };
    projects::link(connection, project, &[path])
}

fn linked(connection: &Connection) -> Result<Vec<Linked>> {
    let mut statement = connection.prepare_cached(
        "SELECT name, path, project_id FROM repos JOIN projects ON projects.id = project_id
         ORDER BY path",
    )?;
    let rows = statement.query_map([], |row| {
        let linked = Linked {
            project: row.get(0)?,
            path: row.get(1)?,
            features: Vec::new(),
        };
        Ok((linked, row.get(2)?))
    })?;
    let mut all = Vec::new();
    for row in rows {
        let (mut linked, project) = row?;
        linked.features = story::known_features(connection, project)?;
        linked.features.extend(plan::waiting(connection, project)?);
        all.push(linked);
    }
    Ok(all)
}

fn take(connection: &mut Connection, bridge: &Bridge) -> Result<bool> {
    let files = waiting(&bridge.outbox());
    if files.is_empty() {
        return Ok(false);
    }
    let calendar = Calendar {
        zone: Local,
        cutoff_hour: Settings::load(connection)?.day_cutoff_hour,
    };
    let mut any = false;
    for file in files {
        let Some(logged) = read::<Logged>(&file) else {
            // Kept, but not tried again.
            fs::rename(&file, file.with_extension("unreadable"))?;
            continue;
        };
        // The repo may have been unlinked meanwhile. The report then waits, in
        // case it is linked again.
        if entries::log(connection, &calendar, &logged)? {
            fs::remove_file(&file)?;
            any = true;
        }
    }
    Ok(any)
}

fn forget_old_sessions(bridge: &Bridge) {
    let Some(limit) = SystemTime::now().checked_sub(config::BRIDGE_SESSION_KEPT) else {
        return;
    };
    for entry in fs::read_dir(bridge.sessions())
        .into_iter()
        .flatten()
        .flatten()
    {
        let modified = entry.metadata().and_then(|data| data.modified());
        if modified.is_ok_and(|modified| modified < limit) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::entries::WorkState;

    fn report(repo: &str, feature: &str) -> Logged {
        Logged {
            repo: repo.into(),
            session: "s".into(),
            source: "claude".into(),
            feature: feature.into(),
            state: WorkState::Works,
            kind: None,
            did: "Something".into(),
            broken: String::new(),
            next: String::new(),
            since: 100,
            at: 200,
            day: None,
        }
    }

    #[test]
    fn reports_wait_until_they_can_be_placed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("logbook.db"));
        let bridge = Bridge::new(dir.path().join("agent"));
        let mut published = None;
        let mut exchange = || exchange(&db, &bridge, &mut published).unwrap().any;
        let entries = || -> u32 {
            db.with(|c| Ok(c.query_row("SELECT count(*) FROM work_entries", [], |r| r.get(0))?))
                .unwrap()
        };
        assert!(!exchange());
        assert!(bridge.linked().is_empty());

        bridge.report(&report("one", "A")).unwrap();
        bridge.report(&report("one", "B")).unwrap();
        fs::write(bridge.outbox().join("0.json"), "{ half").unwrap();
        assert!(!exchange(), "no such repo yet");
        assert_eq!(entries(), 0);

        db.with(|c| {
            c.execute_batch(
                "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'One', '', 0);
                 INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one');",
            )?;
            Ok(())
        })
        .unwrap();
        assert!(exchange());
        assert_eq!(entries(), 2);
        assert_eq!(bridge.linked()[0].project, "One");
        assert!(!exchange(), "each is taken once");
        assert_eq!(entries(), 2);
        let left: Vec<_> = fs::read_dir(bridge.outbox())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["0.unreadable"]);
    }

    #[test]
    fn a_repo_is_added_with_the_reports_about_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let db = Db::open(&root.join("logbook.db"));
        let bridge = Bridge::new(root.join("agent"));
        let repo = |name: &str| {
            git2::Repository::init(root.join(name)).unwrap();
            root.join(name).display().to_string()
        };
        let (app, site) = (repo("app"), repo("site"));
        let add = |path: &str, name: &str| {
            let (path, name) = (path.into(), name.into());
            bridge.add(&Addition { path, name }).unwrap();
        };
        add(&app, "Trail map");
        add(&root.join("gone").display().to_string(), "Gone");
        assert_eq!(bridge.linked().len(), 2, "known before the app takes them");
        bridge.report(&report(&app, "A")).unwrap();

        let mut published = None;
        let news = exchange(&db, &bridge, &mut published).unwrap();
        assert_eq!(
            news,
            News {
                added: true,
                any: true
            }
        );
        add(&site, "trail MAP");
        add(&app, "Another name");
        exchange(&db, &bridge, &mut published).unwrap();
        let linked: Vec<_> = bridge.linked().into_iter().map(|l| l.project).collect();
        assert_eq!(linked, ["Trail map", "Trail map"]);
        let projects: u32 = db
            .with(|c| Ok(c.query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(projects, 1);
        assert_eq!(
            exchange(&db, &bridge, &mut published).unwrap(),
            News::default()
        );
    }

    #[test]
    fn a_session_name_cannot_leave_the_folder() {
        let bridge = Bridge::new("x".into());
        let file = bridge.session_file("../../evil:name");
        assert_eq!(file.parent(), Some(bridge.sessions().as_path()));
        assert_eq!(file.file_name(), Some(OsStr::new("session-evilname.json")));
    }
}
