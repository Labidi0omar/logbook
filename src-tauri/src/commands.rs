//! Everything the UI can ask for. `(async)` keeps the work off the UI thread.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::http::HeaderValue;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

use crate::ai::{api, cli, ProviderId};
use crate::backup::Backups;
use crate::bridge::Bridge;
use crate::cards::{self, CardText};
use crate::catch_up::{self, CatchUp};
use crate::connect::{self, Connections};
use crate::days::Calendar;
use crate::db::Db;
use crate::entries::{self, WorkState};
use crate::error::{AppError, Result};
use crate::find_projects::{self, Reporters};
use crate::github::{self, GitHubStatus, SignIn};
use crate::goals::{self, Goal, GoalEdit, ItemEdit};
use crate::history::{self, Day, GitHistory, Week};
use crate::home::{self, Home};
use crate::hotkeys::{self, HotkeyProblems};
use crate::inbox::{self, Inbox, Pasted, Source};
use crate::inbox_watch::{self, Problem};
use crate::open_agent::{self, ClaudeIn};
use crate::plan::{self, PlanEdit, PlanItem, PlanKind, PlanStage};
use crate::projects::{self, Activity, FoundRepo, Tracking};
use crate::repos::{self, CommitDetails, GitTask, Repos};
use crate::scanner::{self, Scanner};
use crate::search::{self, Found};
use crate::settings::Settings;
use crate::status::{self, Freeze};
use crate::story::{self, Story};
use crate::stuck::{self, Situation};
use crate::summarizer::{self, AiStatus, Summarizer};
use crate::transfer::{self, ImportPreview};
use crate::{backup, chats, config, git, tracking, DataDir, Notice};

/// Also used in `src/lib/api.ts`.
const PASTED_HEADER: &str = "x-pasted-file";

#[derive(Serialize, TS)]
#[ts(export)]
pub struct AppInfo {
    version: String,
    data_dir: String,
}

#[tauri::command(async)]
pub fn app_info(app: AppHandle, data_dir: State<'_, DataDir>) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: data_dir.0.display().to_string(),
    }
}

/// What happened while Logbook started, if the user should know. Only once.
#[tauri::command(async)]
pub fn startup_notice(notice: State<'_, Notice>) -> Result<Option<String>> {
    notice.take().transpose()
}

/// Asks the system, because it can also be changed there.
#[tauri::command(async)]
pub fn starts_with_system(app: AppHandle) -> Result<bool> {
    Ok(app.autolaunch().is_enabled()?)
}

#[tauri::command(async)]
pub fn set_starts_with_system(app: AppHandle, on: bool) -> Result<()> {
    let autostart = app.autolaunch();
    if on {
        autostart.enable()?;
    } else {
        autostart.disable()?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn get_backups(
    data_dir: State<'_, DataDir>,
    problem: State<'_, backup::Problem>,
) -> Result<Backups> {
    backup::status(&data_dir.0, &problem)
}

/// Asks where to save it. Returns a message, or `None` if that was cancelled.
#[tauri::command(async)]
pub fn export_data(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
) -> Result<Option<String>> {
    let name = format!("logbook-{}.zip", Local::now().format("%Y-%m-%d"));
    let picked = app
        .dialog()
        .file()
        .set_title("Export everything")
        .set_file_name(name)
        .add_filter("Zip file", &["zip"])
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = local_path(picked)?;
    let missing = transfer::export(&db, &data_dir.0, &path)?;
    let mut message = format!("Exported to {}.", path.display());
    if missing > 0 {
        message.push_str(&format!(
            " {missing} inbox files weren't in Logbook's folder any more."
        ));
    }
    Ok(Some(message))
}

/// Asks for a file and says what is in it. Nothing changes yet.
#[tauri::command(async)]
pub fn pick_import(
    app: AppHandle,
    data_dir: State<'_, DataDir>,
    from_backups: bool,
) -> Result<Option<ImportPreview>> {
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Choose an export or a backup")
        .add_filter("Logbook export or backup", &["zip", "db"]);
    if from_backups {
        dialog = dialog.set_directory(backup::folder(&data_dir.0));
    }
    match dialog.blocking_pick_file() {
        Some(picked) => Ok(Some(transfer::preview(&local_path(picked)?)?)),
        None => Ok(None),
    }
}

/// Replaces everything with what is in the file, and starts Logbook again.
#[tauri::command(async)]
pub fn import_data(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    path: PathBuf,
) -> Result<()> {
    transfer::prepare(&db, &data_dir.0, &path)?;
    app.request_restart();
    Ok(())
}

fn local_path(picked: FilePath) -> Result<PathBuf> {
    picked
        .into_path()
        .map_err(|_| AppError::InvalidInput("That place isn't on this computer.".into()))
}

#[tauri::command(async)]
pub fn get_settings(db: State<'_, Db>) -> Result<Settings> {
    db.with(|connection| Settings::load(connection))
}

#[tauri::command(async)]
pub fn save_settings(
    app: AppHandle,
    db: State<'_, Db>,
    scanner: State<'_, Scanner>,
    data_dir: State<'_, DataDir>,
    settings: Settings,
) -> Result<Settings> {
    // Not while the database is in use: hotkeys are changed on the main thread,
    // and that one may be waiting for the database.
    let settings = settings.checked()?;
    let before = db.with(|connection| Settings::load(connection))?;
    hotkeys::change(&app, &before, &settings)?;
    let saved = match store_settings(&db, &data_dir.0, settings.clone()) {
        Ok(saved) => saved,
        Err(error) => {
            let _ = hotkeys::change(&app, &settings, &before);
            return Err(error);
        }
    };
    if saved.author_emails != before.author_emails {
        scanner.scan_all();
    }
    app.set_theme(saved.theme.for_window());
    scanner::announce(&app);
    Ok(saved)
}

fn store_settings(db: &Db, data_dir: &Path, settings: Settings) -> Result<Settings> {
    db.with(|connection| {
        let before = Settings::load(connection)?;
        let active = status::active_count(connection)?;
        if settings.active_project_limit < before.active_project_limit.min(active) {
            return Err(AppError::InvalidSetting {
                field: "active_project_limit",
                message: format!("{active} projects are active. Freeze one first."),
            });
        }
        let new_inbox = (settings.inbox_folder != before.inbox_folder)
            .then(|| inbox_watch::existing_files(&settings.inbox_folder, data_dir))
            .transpose()?;
        let saved = settings.save(connection)?;
        if let Some(files) = new_inbox {
            inbox_watch::skip(connection, &files)?;
        }
        if saved.ignore_patterns != before.ignore_patterns {
            tracking::apply_ignore_patterns(connection, &saved.ignore_patterns)?;
        }
        if saved.author_emails != before.author_emails {
            tracking::forget_tips(connection)?;
        }
        let affects_time = |s: &Settings| {
            (
                s.day_cutoff_hour,
                s.session_gap_minutes,
                s.session_lead_in_minutes,
                s.count_chats,
            )
        };
        if affects_time(&saved) != affects_time(&before)
            || saved.ignore_patterns != before.ignore_patterns
        {
            tracking::rebuild(connection, Local, Local::now().timestamp())?;
        }
        Ok(saved)
    })
}

#[tauri::command(async)]
pub fn hotkey_problems(app: AppHandle) -> HotkeyProblems {
    hotkeys::problems(&app)
}

/// Call it with `true` while the user presses new keys, and then with `false`.
#[tauri::command(async)]
pub fn pause_hotkeys(app: AppHandle, db: State<'_, Db>, paused: bool) -> Result<()> {
    let settings = db.with(|connection| Settings::load(connection))?;
    hotkeys::pause(&app, &settings, paused);
    Ok(())
}

#[tauri::command(async)]
pub fn stuck_situation(
    db: State<'_, Db>,
    project_id: i64,
    repo_id: Option<i64>,
) -> Result<Situation> {
    stuck::situation(&db, project_id, repo_id)
}

/// Returns the prompt for the clipboard.
#[tauri::command(async)]
pub fn copy_stuck(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    repo_id: Option<i64>,
    question: String,
) -> Result<String> {
    let prompt = stuck::copy(&db, project_id, repo_id, &question)?;
    scanner::announce(&app);
    Ok(prompt)
}

/// Opens the user's agent on the question.
#[tauri::command(async)]
pub fn open_stuck(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    project_id: i64,
    repo_id: Option<i64>,
    question: String,
    agent: ProviderId,
) -> Result<ClaudeIn> {
    let folder = &data_dir.0;
    let opened = stuck::open(&app, &db, folder, project_id, repo_id, &question, agent)?;
    scanner::announce(&app);
    Ok(opened)
}

#[tauri::command(async)]
pub fn open_data_dir(app: AppHandle, data_dir: State<'_, DataDir>) -> Result<()> {
    app.opener()
        .open_path(data_dir.0.display().to_string(), None::<&str>)?;
    Ok(())
}

#[tauri::command(async)]
pub fn get_tracking(db: State<'_, Db>) -> Result<Tracking> {
    db.with(|connection| projects::tracking(connection, Local, Local::now().timestamp()))
}

#[tauri::command(async)]
pub fn get_activity(
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    project_id: i64,
) -> Result<Activity> {
    db.with(|connection| projects::activity(connection, &data_dir.0, project_id))
}

#[tauri::command(async)]
pub fn get_heatmap(db: State<'_, Db>) -> Result<Vec<Day>> {
    db.with(|connection| history::heatmap(connection, today(&calendar(connection)?)))
}

#[tauri::command(async)]
pub fn get_home(db: State<'_, Db>) -> Result<Home> {
    db.with(|connection| home::load(connection, &calendar(connection)?, Local::now().timestamp()))
}

#[tauri::command(async)]
pub fn get_week(db: State<'_, Db>) -> Result<Week> {
    db.with(|connection| {
        let calendar = calendar(connection)?;
        history::week(connection, &calendar, today(&calendar))
    })
}

fn calendar(connection: &Connection) -> Result<Calendar<Local>> {
    Ok(Calendar {
        zone: Local,
        cutoff_hour: Settings::load(connection)?.day_cutoff_hour,
    })
}

fn today(calendar: &Calendar<Local>) -> NaiveDate {
    calendar.day_of(Local::now().timestamp())
}

#[tauri::command(async)]
pub fn create_project(app: AppHandle, db: State<'_, Db>, name: String) -> Result<i32> {
    let id = db.with(|connection| projects::create(connection, &name, Local::now().timestamp()))?;
    scanner::announce(&app);
    Ok(id)
}

#[tauri::command(async)]
pub fn update_project(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    name: String,
    color: String,
) -> Result<()> {
    db.with(|connection| projects::update(connection, project_id, &name, &color))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_project(
    app: AppHandle,
    db: State<'_, Db>,
    scanner: State<'_, Scanner>,
    project_id: i64,
) -> Result<()> {
    db.with(|connection| {
        connection.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        tracking::forget_tips(connection)?;
        tracking::rebuild(connection, Local, Local::now().timestamp())
    })?;
    scanner.scan_all();
    scanner::announce(&app);
    Ok(())
}

/// Shows the system's folder picker. `None` means it was cancelled.
#[tauri::command(async)]
pub fn pick_folder(app: AppHandle, title: String) -> Result<Option<String>> {
    let Some(picked) = app.dialog().file().set_title(title).blocking_pick_folder() else {
        return Ok(None);
    };
    Ok(Some(local_path(picked)?.display().to_string()))
}

#[tauri::command(async)]
pub fn find_repos(db: State<'_, Db>, folder: String) -> Result<Vec<FoundRepo>> {
    let found = git::find_repos(Path::new(&folder));
    if found.is_empty() {
        return Err(AppError::InvalidInput(
            "No git repo in that folder, or up to 2 levels below it.".into(),
        ));
    }
    db.with(|connection| projects::with_owners(connection, found))
}

#[tauri::command(async)]
pub fn link_repos(
    app: AppHandle,
    db: State<'_, Db>,
    scanner: State<'_, Scanner>,
    project_id: i64,
    paths: Vec<PathBuf>,
) -> Result<()> {
    db.with(|connection| projects::link(connection, project_id, &paths))?;
    scanner.scan_all();
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn unlink_repo(
    app: AppHandle,
    db: State<'_, Db>,
    scanner: State<'_, Scanner>,
    repo_id: i64,
) -> Result<()> {
    db.with(|connection| {
        connection.execute("DELETE FROM repos WHERE id = ?1", [repo_id])?;
        tracking::forget_tips(connection)?;
        tracking::rebuild(connection, Local, Local::now().timestamp())
    })?;
    scanner.scan_all();
    scanner::announce(&app);
    Ok(())
}

/// `make_room` is needed when the limit is reached.
#[tauri::command(async)]
pub fn activate_project(app: AppHandle, project_id: i64, make_room: Option<Freeze>) -> Result<()> {
    let now = Local::now().timestamp();
    scanner::after_timer_change(&app, now, |connection| {
        status::activate(connection, project_id, make_room.as_ref(), now)
    })
}

#[tauri::command(async)]
pub fn freeze_project(app: AppHandle, freeze: Freeze) -> Result<()> {
    let now = Local::now().timestamp();
    scanner::after_timer_change(&app, now, |connection| {
        let transaction = connection.transaction()?;
        status::freeze(&transaction, &freeze, now)?;
        Ok(transaction.commit()?)
    })
}

#[tauri::command(async)]
pub fn finish_project(app: AppHandle, project_id: i64) -> Result<()> {
    let now = Local::now().timestamp();
    scanner::after_timer_change(&app, now, |connection| {
        let transaction = connection.transaction()?;
        status::finish(&transaction, project_id, now)?;
        Ok(transaction.commit()?)
    })
}

/// Also ends the session running on another project.
#[tauri::command(async)]
pub fn start_session(app: AppHandle, project_id: i64) -> Result<()> {
    scanner::start_session(&app, project_id)
}

#[tauri::command(async)]
pub fn stop_session(app: AppHandle) -> Result<()> {
    scanner::stop_session(&app)
}

#[tauri::command(async)]
pub fn set_allow_ai(app: AppHandle, db: State<'_, Db>, project_id: i64, allow: bool) -> Result<()> {
    db.with(|connection| {
        connection.execute(
            "UPDATE projects SET allow_ai = ?2 WHERE id = ?1",
            (project_id, allow),
        )?;
        Ok(())
    })?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn edit_card(app: AppHandle, db: State<'_, Db>, card_id: i64, text: CardText) -> Result<()> {
    db.with(|connection| cards::edit(connection, card_id, text))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_card_note(app: AppHandle, db: State<'_, Db>, card_id: i64, note: String) -> Result<()> {
    db.with(|connection| cards::set_note(connection, card_id, &note))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn finish_step(app: AppHandle, db: State<'_, Db>, card_id: i64, done: bool) -> Result<()> {
    db.with(|connection| cards::finish_step(connection, card_id, done))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn retry_card(
    app: AppHandle,
    db: State<'_, Db>,
    summarizer: State<'_, Summarizer>,
    card_id: i64,
) -> Result<()> {
    db.with(|connection| cards::retry(connection, card_id))?;
    summarizer.wake();
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn get_inbox(
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    problem: State<'_, Problem>,
) -> Result<Inbox> {
    db.with(|connection| inbox::load(connection, &data_dir.0, problem.get()))
}

/// Adds dropped files. Returns why some of them couldn't be added.
#[tauri::command(async)]
pub fn add_files(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    paths: Vec<PathBuf>,
    project_id: Option<i64>,
) -> Vec<String> {
    let now = Local::now().timestamp();
    let add = |path: &PathBuf| {
        let stored = inbox::copy(&data_dir.0, path)?;
        inbox::add_file(&db, &stored, Source::Drop, project_id, None, now)
    };
    let problems = paths
        .iter()
        .filter_map(|path| add(path).err())
        .map(|error| error.to_string())
        .collect();
    scanner::announce(&app);
    problems
}

/// The file is the raw body of the call, so it isn't turned into JSON. Its name
/// and project are in a header.
#[tauri::command(async)]
pub fn add_pasted_file(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    request: Request<'_>,
) -> Result<()> {
    let InvokeBody::Raw(content) = request.body() else {
        return Err(AppError::InvalidInput("That isn't a file.".into()));
    };
    let header = request.headers().get(PASTED_HEADER);
    let pasted: Pasted =
        serde_json::from_slice(header.map(HeaderValue::as_bytes).unwrap_or_default())?;
    let stored = inbox::store(&data_dir.0, &pasted.name, content.as_slice())?;
    let now = Local::now().timestamp();
    inbox::add_file(
        &db,
        &stored,
        Source::Paste,
        pasted.project_id,
        pasted.entry_id,
        now,
    )?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn add_text(
    app: AppHandle,
    db: State<'_, Db>,
    text: String,
    project_id: Option<i64>,
) -> Result<()> {
    let now = Local::now().timestamp();
    db.with(|connection| inbox::add_text(connection, &text, project_id, now))?;
    scanner::announce(&app);
    Ok(())
}

/// Without a project the item goes back to the inbox.
#[tauri::command(async)]
pub fn set_item_project(
    app: AppHandle,
    db: State<'_, Db>,
    item_id: i64,
    project_id: Option<i64>,
) -> Result<()> {
    db.with(|connection| inbox::set_project(connection, item_id, project_id))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_item_note(app: AppHandle, db: State<'_, Db>, item_id: i64, note: String) -> Result<()> {
    db.with(|connection| inbox::set_note(connection, item_id, &note))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_item(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    item_id: i64,
) -> Result<()> {
    let deleted = db.with(|connection| inbox::delete(connection, &data_dir.0, item_id));
    scanner::announce(&app);
    deleted
}

/// Shows the file in the system's file manager. It is never opened from here,
/// because a program in the inbox would then start.
#[tauri::command(async)]
pub fn show_item_file(
    app: AppHandle,
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    item_id: i64,
) -> Result<()> {
    if let Some(path) =
        db.with(|connection| inbox::stored_path(connection, &data_dir.0, item_id))?
    {
        app.opener().reveal_item_in_dir(path)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn search(db: State<'_, Db>, query: String) -> Result<Found> {
    db.with(|connection| search::find(connection, &query))
}

/// The commits of the latest `days` days that have any. With a `text`, the ones
/// that have it instead.
#[tauri::command(async)]
pub fn get_git_history(
    db: State<'_, Db>,
    project_id: Option<i64>,
    days: u32,
    text: String,
) -> Result<GitHistory> {
    db.with(|connection| {
        let calendar = calendar(connection)?;
        match text.trim() {
            "" => history::git(connection, &calendar, project_id, days),
            text => history::find_commits(connection, &calendar, project_id, text),
        }
    })
}

/// Reads every linked repo, so it takes a moment.
#[tauri::command(async)]
pub fn get_repos(db: State<'_, Db>) -> Result<Repos> {
    let request = db.with(|connection| repos::request(connection))?;
    request.read(Local::now().timestamp())
}

#[tauri::command(async)]
pub fn get_commit(db: State<'_, Db>, hash: String) -> Result<CommitDetails> {
    let (path, message) = db.with(|connection| repos::find_commit(connection, &hash))?;
    repos::commit_details(&path, &hash, &message)
}

#[tauri::command(async)]
pub fn open_repo_folder(app: AppHandle, db: State<'_, Db>, repo_id: i64) -> Result<()> {
    let folder = db.with(|connection| repos::folder(connection, repo_id))?;
    app.opener()
        .open_path(folder.display().to_string(), None::<&str>)?;
    Ok(())
}

/// Opens the repo's page in the browser.
#[tauri::command(async)]
pub fn open_repo_page(app: AppHandle, db: State<'_, Db>, repo_id: i64) -> Result<()> {
    let folder = db.with(|connection| repos::folder(connection, repo_id))?;
    app.opener()
        .open_url(repos::page_address(&folder)?, None::<&str>)?;
    Ok(())
}

/// Opens the agent in the repo, with the request already written.
#[tauri::command(async)]
pub fn ask_git(
    app: AppHandle,
    db: State<'_, Db>,
    repo_id: i64,
    agent: ProviderId,
    task: GitTask,
) -> Result<ClaudeIn> {
    let (folder, settings, github) = db.with(|connection| {
        Ok((
            repos::folder(connection, repo_id)?,
            Settings::load(connection)?,
            github::account(connection)?,
        ))
    })?;
    let prompt = task.prompt(github.as_ref().map(|account| account.login.as_str()));
    open_agent::start(&app, &settings, agent, &folder, &prompt, None)
}

#[tauri::command(async)]
pub fn get_catch_up(db: State<'_, Db>, project_id: i64) -> Result<CatchUp> {
    catch_up::overview(&db, project_id)
}

#[tauri::command(async)]
pub fn get_reporters(db: State<'_, Db>) -> Result<Reporters> {
    db.with(|connection| find_projects::reporters(connection))
}

/// Reads every session Claude Code has, so it can take a minute.
#[tauri::command(async)]
pub fn copy_find_projects(db: State<'_, Db>, bridge: State<'_, Bridge>) -> Result<String> {
    find_projects::copy(&db, &bridge)
}

#[tauri::command(async)]
pub fn open_find_projects(
    app: AppHandle,
    db: State<'_, Db>,
    bridge: State<'_, Bridge>,
    agent: ProviderId,
) -> Result<ClaudeIn> {
    find_projects::open(&app, &db, &bridge, agent)
}

#[tauri::command(async)]
pub fn copy_catch_up(
    db: State<'_, Db>,
    bridge: State<'_, Bridge>,
    project_id: i64,
) -> Result<String> {
    catch_up::copy(&db, &bridge, project_id)
}

#[tauri::command(async)]
pub fn open_catch_up(
    app: AppHandle,
    db: State<'_, Db>,
    bridge: State<'_, Bridge>,
    project_id: i64,
    agent: ProviderId,
) -> Result<ClaudeIn> {
    catch_up::open(&app, &db, &bridge, project_id, agent)
}

#[tauri::command(async)]
pub fn get_story(
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    project_id: i64,
) -> Result<Story> {
    db.with(|connection| story::load(connection, &data_dir.0, &calendar(connection)?, project_id))
}

/// Opens the session in Claude Code again.
#[tauri::command(async)]
pub fn continue_chat(app: AppHandle, db: State<'_, Db>, chat_id: i64) -> Result<()> {
    let (chat, settings) = db.with(|connection| {
        Ok((
            stored_chat(connection, chat_id)?,
            Settings::load(connection)?,
        ))
    })?;
    open_agent::resume(&app, &settings, Path::new(&chat.folder), &chat.session)
}

fn stored_chat(connection: &Connection, id: i64) -> Result<chats::Stored> {
    chats::find(connection, id)?
        .ok_or_else(|| AppError::InvalidInput("That session doesn't exist anymore.".into()))
}

/// Has the user's AI read the session and write down its features.
#[tauri::command(async)]
pub fn summarize_chat(app: AppHandle, db: State<'_, Db>, chat_id: i64) -> Result<()> {
    let chat = db.with(|connection| stored_chat(connection, chat_id))?;
    off_the_runtime(|| summarizer::summarize_chat(&app, &chat))?;
    scanner::announce(&app);
    Ok(())
}

/// Deletes a card with everything on it. Pictures stay with the project.
#[tauri::command(async)]
pub fn delete_session(
    app: AppHandle,
    db: State<'_, Db>,
    chat_id: Option<i64>,
    entry_ids: Vec<i64>,
) -> Result<()> {
    db.with(|connection| {
        let transaction = connection.transaction()?;
        for id in entry_ids {
            entries::delete(&transaction, id)?;
        }
        if let Some(id) = chat_id {
            chats::forget(&transaction, id)?;
        }
        Ok(transaction.commit()?)
    })?;
    // The time of a deleted session no longer counts.
    scanner::recount(&app)
}

/// Where in the history something new belongs.
#[derive(Deserialize, TS)]
#[ts(export)]
pub struct Moment {
    /// Empty if it isn't about a session.
    session: String,
    /// The end of that session. `null` is now.
    #[ts(type = "number | null")]
    at: Option<i64>,
}

impl Moment {
    fn time(&self) -> i64 {
        self.at.unwrap_or_else(|| Local::now().timestamp())
    }
}

/// Returns its id, to add pictures to it.
#[tauri::command(async)]
pub fn add_note(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    moment: Moment,
    note: String,
) -> Result<i32> {
    let (session, at) = (&moment.session, moment.time());
    let id = db.with(|connection| entries::add_note(connection, project_id, session, &note, at))?;
    scanner::announce(&app);
    Ok(id)
}

#[tauri::command(async)]
pub fn add_feature(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    moment: Moment,
    name: String,
    state: WorkState,
) -> Result<()> {
    let (session, at) = (&moment.session, moment.time());
    db.with(|connection| {
        let calendar = calendar(connection)?;
        entries::add_feature(connection, &calendar, project_id, session, &name, state, at)
    })?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_entry_note(
    app: AppHandle,
    db: State<'_, Db>,
    entry_id: i64,
    note: String,
) -> Result<()> {
    db.with(|connection| entries::set_note(connection, entry_id, &note))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_entry_state(
    app: AppHandle,
    db: State<'_, Db>,
    entry_id: i64,
    state: WorkState,
) -> Result<()> {
    db.with(|connection| entries::set_state(connection, entry_id, state))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn connections() -> Result<Connections> {
    connect::status()
}

#[tauri::command(async)]
pub fn connect_agent(bridge: State<'_, Bridge>, agent: ProviderId) -> Result<()> {
    connect::connect(&bridge, agent)
}

#[tauri::command(async)]
pub fn disconnect_agent(agent: ProviderId) -> Result<()> {
    connect::disconnect(agent)
}

#[tauri::command(async)]
pub fn get_plan(
    db: State<'_, Db>,
    data_dir: State<'_, DataDir>,
    project_id: i64,
) -> Result<Vec<PlanItem>> {
    db.with(|connection| plan::load(connection, &data_dir.0, project_id))
}

#[tauri::command(async)]
pub fn add_plan_item(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    title: String,
    kind: Option<PlanKind>,
    stage: PlanStage,
) -> Result<()> {
    let now = Local::now().timestamp();
    db.with(|connection| plan::add(connection, project_id, &title, kind, stage, now))?;
    scanner::announce(&app);
    Ok(())
}

/// Makes an idea of something in the inbox.
#[tauri::command(async)]
pub fn plan_inbox_item(
    app: AppHandle,
    db: State<'_, Db>,
    item_id: i64,
    project_id: i64,
    title: String,
    kind: Option<PlanKind>,
) -> Result<()> {
    let now = Local::now().timestamp();
    db.with(|connection| plan::add_from_inbox(connection, item_id, project_id, &title, kind, now))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn edit_plan_item(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    title: String,
    edit: PlanEdit,
) -> Result<()> {
    let now = Local::now().timestamp();
    db.with(|connection| plan::edit(connection, project_id, &title, &edit, now))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_plan_item(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    title: String,
) -> Result<()> {
    db.with(|connection| plan::delete(connection, project_id, &title))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn get_goals(db: State<'_, Db>) -> Result<Vec<Goal>> {
    let now = Local::now().timestamp();
    db.with(|connection| goals::all(connection, &calendar(connection)?, now))
}

#[tauri::command(async)]
pub fn create_goal(app: AppHandle, db: State<'_, Db>, title: String) -> Result<()> {
    db.with(|connection| goals::create(connection, &title, Local::now().timestamp()))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn update_goal(app: AppHandle, db: State<'_, Db>, goal_id: i64, edit: GoalEdit) -> Result<()> {
    db.with(|connection| goals::update(connection, goal_id, &edit))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_goal(app: AppHandle, db: State<'_, Db>, goal_id: i64) -> Result<()> {
    db.with(|connection| goals::delete(connection, goal_id))?;
    scanner::announce(&app);
    Ok(())
}

/// Without a goal the project is unlinked.
#[tauri::command(async)]
pub fn link_goal(
    app: AppHandle,
    db: State<'_, Db>,
    project_id: i64,
    goal_id: Option<i64>,
) -> Result<()> {
    db.with(|connection| goals::link(connection, project_id, goal_id))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn add_goal_item(app: AppHandle, db: State<'_, Db>, goal_id: i64, text: String) -> Result<()> {
    db.with(|connection| goals::add_item(connection, goal_id, &text))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn update_goal_item(
    app: AppHandle,
    db: State<'_, Db>,
    item_id: i64,
    edit: ItemEdit,
) -> Result<()> {
    db.with(|connection| goals::update_item(connection, item_id, &edit))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_goal_item(app: AppHandle, db: State<'_, Db>, item_id: i64) -> Result<()> {
    db.with(|connection| goals::delete_item(connection, item_id))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn ai_status(db: State<'_, Db>) -> Result<AiStatus> {
    off_the_runtime(|| summarizer::status(&db))
}

#[tauri::command(async)]
pub fn test_ai(app: AppHandle, provider: ProviderId) -> Result<()> {
    off_the_runtime(|| summarizer::test(&app, provider))
}

/// Runs the agent's own sign-in, and returns once the user is done with it.
#[tauri::command(async)]
pub fn sign_in(app: AppHandle, db: State<'_, Db>, provider: ProviderId) -> Result<()> {
    cli::sign_in(provider)?;
    db.with(|connection| summarizer::unblock(connection, provider))?;
    scanner::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn github_status(db: State<'_, Db>, sign_in: State<'_, SignIn>) -> Result<GitHubStatus> {
    github::status(&db, &sign_in)
}

/// Returns with a code for the user, and goes on in the background.
#[tauri::command(async)]
pub fn github_sign_in(
    app: AppHandle,
    db: State<'_, Db>,
    sign_in: State<'_, SignIn>,
) -> Result<GitHubStatus> {
    off_the_runtime(|| github::start(&app))?;
    github::status(&db, &sign_in)
}

/// Opens the page where the user types the code.
#[tauri::command(async)]
pub fn github_open(app: AppHandle) -> Result<()> {
    Ok(app
        .opener()
        .open_url(config::GITHUB_CODE_PAGE, None::<&str>)?)
}

#[tauri::command(async)]
pub fn github_cancel(sign_in: State<'_, SignIn>) {
    sign_in.cancel();
}

#[tauri::command(async)]
pub fn github_sign_out(app: AppHandle) -> Result<()> {
    github::sign_out(&app)
}

#[tauri::command(async)]
pub fn unblock_ai(app: AppHandle, db: State<'_, Db>, provider: ProviderId) -> Result<()> {
    db.with(|connection| summarizer::unblock(connection, provider))?;
    scanner::announce(&app);
    Ok(())
}

/// An empty key removes the stored one. The key is never sent back to the UI.
#[tauri::command(async)]
pub fn set_api_key(key: String) -> Result<()> {
    off_the_runtime(|| api::set_key(&key))
}

/// Blocking network and keychain calls aren't allowed on the threads that
/// commands run on.
fn off_the_runtime<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|scope| {
        scope
            .spawn(work)
            .join()
            .map_err(|_| AppError::ScanStopped)?
    })
}
