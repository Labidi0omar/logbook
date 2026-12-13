//! The background thread that keeps tracking up to date: it reads every repo at
//! startup and every few minutes, and a single repo soon after git changes it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use chrono::Local;
use notify::{Event, PollWatcher, RecursiveMode, Watcher};
use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::Db;
use crate::error::Result;
use crate::summarizer::Summarizer;
use crate::{cards, config, git, projects, timers, tracking, tray};

/// Sent to the UI whenever projects or tracked time may have changed.
const CHANGED_EVENT: &str = "tracking-changed";

enum Message {
    ScanAll,
    /// A session was started or stopped.
    TimerChanged,
    /// Something changed in the `.git` folder of this repo.
    Touched(i64),
}

pub struct Scanner(Sender<Message>);

impl Scanner {
    pub fn scan_all(&self) {
        // This only fails if the thread is gone, and then nothing can scan.
        let _ = self.0.send(Message::ScanAll);
    }
}

pub fn start(app: &AppHandle) -> Result<()> {
    let (sender, inbox) = mpsc::channel();
    app.manage(Scanner(sender.clone()));
    let app = app.clone();
    std::thread::Builder::new()
        .name("scanner".into())
        .spawn(move || run(&app, &sender, &inbox))?;
    Ok(())
}

pub fn start_session(app: &AppHandle, project_id: i64) -> Result<()> {
    let now = Local::now().timestamp();
    after_timer_change(app, now, |connection| {
        timers::start(connection, project_id, now)
    })
}

pub fn stop_session(app: &AppHandle) -> Result<()> {
    let now = Local::now().timestamp();
    after_timer_change(app, now, |connection| timers::stop(connection, now))
}

/// Makes a change that can start or end a session, and lets everything catch up.
pub fn after_timer_change(
    app: &AppHandle,
    now: i64,
    change: impl FnOnce(&mut Connection) -> Result<()>,
) -> Result<()> {
    app.state::<Db>().with(|connection| {
        change(connection)?;
        tracking::rebuild(connection, Local, now)
    })?;
    let _ = app.state::<Scanner>().0.send(Message::TimerChanged);
    app.state::<Summarizer>().wake();
    announce(app);
    Ok(())
}

/// Works the time out again, after something that counts toward it changed.
pub fn recount(app: &AppHandle) -> Result<()> {
    let now = Local::now().timestamp();
    app.state::<Db>()
        .with(|connection| tracking::rebuild(connection, Local, now))?;
    announce(app);
    Ok(())
}

/// Tells the UI and the tray to show the current numbers.
pub fn announce(app: &AppHandle) {
    let _ = app.emit(CHANGED_EVENT, ());
    let now = Local::now().timestamp();
    if let Ok(tracking) = app
        .state::<Db>()
        .with(|connection| projects::tracking(connection, Local, now))
    {
        tray::show_numbers(app, &tracking);
    }
}

fn run(app: &AppHandle, sender: &Sender<Message>, inbox: &Receiver<Message>) {
    let db = app.state::<Db>();
    // Never read: a watcher stops when it is dropped, so they are kept here.
    let mut _watchers: Vec<PollWatcher> = Vec::new();
    // Repos that changed, and when to read them.
    let mut touched: HashMap<i64, Instant> = HashMap::new();
    let mut next_full_scan = Instant::now();
    // The time zone may have changed since the last run, so start with a rebuild.
    let mut stale = true;

    loop {
        let timer_runs = db
            .with(|connection| {
                let before = timers::running(connection)?;
                let runs = timers::keep_alive(connection, Local::now().timestamp())?;
                // It also ends here, when the computer slept.
                stale |= before.is_some();
                Ok(runs)
            })
            .unwrap_or(false);
        let now = Instant::now();
        let mut due: Vec<i64> = Vec::new();
        if now >= next_full_scan {
            next_full_scan = now + config::SCAN_INTERVAL;
            touched.clear();
            due = repo_ids(&db).unwrap_or_default();
            // Watch before reading, so a commit made in between isn't missed.
            // Starting over also picks up folders that were moved or restored.
            _watchers = due
                .iter()
                .filter_map(|id| watch(&db, *id, sender.clone()).ok())
                .collect();
        } else {
            touched.retain(|id, at| {
                if *at <= now {
                    due.push(*id);
                }
                *at > now
            });
        }

        // Without repos the day still has to roll over.
        if due.is_empty() && touched.is_empty() {
            refresh(&db, &mut stale);
            announce(app);
        }
        for id in &due {
            match tracking::scan_repo(&db, *id, Local::now().timestamp()) {
                Ok(changed) => stale |= changed,
                Err(error) => eprintln!("Reading repo {id} failed: {error}"),
            }
            refresh(&db, &mut stale);
            // Also without new commits: the repo's status or the day may differ.
            announce(app);
        }

        let now = Local::now().timestamp();
        let _ = db.with(|connection| cards::create_for_finished(connection, now));
        // Also for a card queued by a session that just ended.
        app.state::<Summarizer>().wake();

        let mut next = touched
            .values()
            .copied()
            .fold(next_full_scan, |first, at| first.min(at));
        if timer_runs {
            next = next.min(Instant::now() + config::TIMER_INTERVAL);
        }
        match inbox.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Message::ScanAll) => next_full_scan = Instant::now(),
            // Counted from the first change, so a busy repo can't postpone it forever.
            Ok(Message::Touched(id)) => {
                touched
                    .entry(id)
                    .or_insert_with(|| Instant::now() + config::WATCH_DELAY);
            }
            Ok(Message::TimerChanged) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Recomputes the derived tables if they are out of date.
fn refresh(db: &Db, stale: &mut bool) {
    if *stale {
        let now = Local::now().timestamp();
        *stale = db
            .with(|connection| tracking::rebuild(connection, Local, now))
            .is_err();
    }
}

fn repo_ids(db: &Db) -> Result<Vec<i64>> {
    db.with(|connection| {
        Ok(connection
            .prepare("SELECT id FROM repos ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    })
}

/// Watches only the places git touches when a branch moves. If this fails, the
/// regular scan still finds new commits.
///
/// This checks file times instead of using the system's change notifications.
/// On Windows those keep a folder open, and the user then can't move or rename
/// their own repo while Logbook runs.
fn watch(db: &Db, repo_id: i64, sender: Sender<Message>) -> Result<PollWatcher> {
    let path: String = db.with(|connection| {
        Ok(
            connection.query_row("SELECT path FROM repos WHERE id = ?1", [repo_id], |row| {
                row.get(0)
            })?,
        )
    })?;
    let git_dir = git::git_dir(Path::new(&path))?;
    let on_event = move |event: notify::Result<Event>| {
        if event.is_ok() {
            let _ = sender.send(Message::Touched(repo_id));
        }
    };
    let every = notify::Config::default().with_poll_interval(config::WATCH_INTERVAL);
    let mut watcher = PollWatcher::new(on_event, every)?;
    watcher.watch(&git_dir, RecursiveMode::NonRecursive)?;
    watcher.watch(
        &git_dir.join("refs").join("heads"),
        RecursiveMode::Recursive,
    )?;
    Ok(watcher)
}
