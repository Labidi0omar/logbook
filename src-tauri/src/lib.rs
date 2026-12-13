mod agent;
mod ai;
mod backup;
mod bridge;
mod cards;
mod catch_up;
mod changes;
mod chats;
mod commands;
mod config;
mod connect;
mod days;
mod db;
mod entries;
mod error;
mod find_projects;
mod git;
mod github;
mod goals;
mod history;
mod home;
mod hotkeys;
mod inbox;
mod inbox_watch;
mod open_agent;
mod plan;
mod projects;
mod repos;
mod scanner;
mod search;
mod sessions;
mod settings;
mod status;
mod story;
mod stuck;
mod summarizer;
mod terminal;
mod timers;
mod tracking;
mod transfer;
mod tray;
mod window;

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use tauri::webview::PageLoadEvent;
use tauri::{App, Manager, WindowEvent};

use bridge::Bridge;
use db::Db;
use error::{AppError, Result};
use settings::Settings;

/// The folder holding everything Logbook stores.
pub struct DataDir(PathBuf);

/// Something that happened during the start and that the user should know.
#[derive(Default)]
pub struct Notice(Mutex<Option<Result<String>>>);

impl Notice {
    pub fn take(&self) -> Option<Result<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Whether to go straight to the tray.
struct StartHidden(bool);

/// What follows `agent`, if an AI started this.
pub fn agent_args(args: &[String]) -> Option<&[String]> {
    let (first, rest) = args.split_first()?;
    (first == config::AGENT_ARG).then_some(rest)
}

pub fn run_agent(args: &[String]) -> std::result::Result<(), impl std::fmt::Display> {
    agent::run(args)
}

pub fn run() -> tauri::Result<()> {
    let app = tauri::Builder::default()
        // Must come first: a second launch only brings the running window forward.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == config::HIDDEN_ARG) {
                window::show(app);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg(config::HIDDEN_ARG)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::startup_notice,
            commands::starts_with_system,
            commands::set_starts_with_system,
            commands::get_backups,
            commands::export_data,
            commands::pick_import,
            commands::import_data,
            commands::get_settings,
            commands::save_settings,
            commands::open_data_dir,
            commands::get_tracking,
            commands::get_activity,
            commands::get_heatmap,
            commands::get_home,
            commands::get_week,
            commands::create_project,
            commands::update_project,
            commands::delete_project,
            commands::pick_folder,
            commands::find_repos,
            commands::link_repos,
            commands::unlink_repo,
            commands::activate_project,
            commands::freeze_project,
            commands::finish_project,
            commands::start_session,
            commands::stop_session,
            commands::set_allow_ai,
            commands::edit_card,
            commands::set_card_note,
            commands::finish_step,
            commands::retry_card,
            commands::get_inbox,
            commands::add_files,
            commands::add_pasted_file,
            commands::add_text,
            commands::set_item_project,
            commands::set_item_note,
            commands::delete_item,
            commands::show_item_file,
            commands::search,
            commands::get_git_history,
            commands::get_repos,
            commands::get_commit,
            commands::open_repo_folder,
            commands::open_repo_page,
            commands::ask_git,
            commands::get_story,
            commands::continue_chat,
            commands::summarize_chat,
            commands::get_catch_up,
            commands::get_reporters,
            commands::copy_find_projects,
            commands::open_find_projects,
            commands::copy_catch_up,
            commands::open_catch_up,
            commands::delete_session,
            commands::add_note,
            commands::add_feature,
            commands::set_entry_note,
            commands::set_entry_state,
            commands::connections,
            commands::connect_agent,
            commands::disconnect_agent,
            commands::hotkey_problems,
            commands::pause_hotkeys,
            commands::stuck_situation,
            commands::copy_stuck,
            commands::open_stuck,
            commands::get_plan,
            commands::add_plan_item,
            commands::plan_inbox_item,
            commands::edit_plan_item,
            commands::delete_plan_item,
            commands::get_goals,
            commands::create_goal,
            commands::update_goal,
            commands::delete_goal,
            commands::link_goal,
            commands::add_goal_item,
            commands::update_goal_item,
            commands::delete_goal_item,
            commands::ai_status,
            commands::test_ai,
            commands::sign_in,
            commands::github_status,
            commands::github_sign_in,
            commands::github_open,
            commands::github_cancel,
            commands::github_sign_out,
            commands::unblock_ai,
            commands::set_api_key,
        ])
        .setup(|app| {
            let imported = open_database(app);
            summarizer::start(app.handle())?;
            let tray_works = match tray::create(app) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("No tray icon: {error}");
                    false
                }
            };
            if let Some(window) = app.get_webview_window("main") {
                window::match_title_bar(&window);
                let main = window.clone();
                window.on_window_event(move |event| match event {
                    // Without a tray there would be no way back to a hidden
                    // window, so closing it then quits as in any other app.
                    WindowEvent::CloseRequested { api, .. } if tray_works => {
                        api.prevent_close();
                        let _ = main.hide();
                    }
                    WindowEvent::ThemeChanged(_) => window::match_title_bar(&main),
                    _ => {}
                });
            }
            // After an import the window was open, whatever the app was started with.
            let hidden = std::env::args().any(|arg| arg == config::HIDDEN_ARG);
            app.manage(StartHidden(hidden && tray_works && !imported));
            scanner::start(app.handle())?;
            hotkeys::start(app.handle());
            inbox_watch::start(app.handle())?;
            backup::start(app.handle())?;
            bridge::start(app.handle(), bridge_folder(app)?)?;
            chats::start(app.handle())?;
            Ok(())
        })
        // The window starts hidden and appears once the page is there, so it
        // never flashes blank.
        .on_page_load(|webview, payload| {
            let hidden = webview
                .try_state::<StartHidden>()
                .is_some_and(|start| start.0);
            if payload.event() == PageLoadEvent::Finished && !hidden {
                let _ = webview.window().show();
            }
        })
        .build(tauri::generate_context!())?;

    app.run(|app, event| match event {
        tauri::RunEvent::Exit => {
            // The card is only queued here and gets written on the next start.
            let now = chrono::Local::now().timestamp();
            let _ = app
                .state::<Db>()
                .with(|connection| timers::stop(connection, now));
            ai::cli::stop_all();
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => window::show(app),
        _ => {}
    });
    Ok(())
}

fn bridge_folder(app: &App) -> Result<Bridge> {
    Ok(Bridge::new(match std::env::var_os(config::DATA_DIR_ENV) {
        Some(folder) => std::path::absolute(folder)?.join(config::BRIDGE_DEV_FOLDER),
        None => app.path().home_dir()?.join(config::BRIDGE_FOLDER),
    }))
}

/// Returns whether an import was put in place, or failed to be.
fn open_database(app: &App) -> bool {
    let folder = match std::env::var_os(config::DATA_DIR_ENV) {
        Some(folder) => Ok(PathBuf::from(folder)),
        None => app.path().app_data_dir(),
    };
    let mut imported = None;
    let (folder, db) = match folder {
        Ok(folder) => {
            imported = transfer::finish(&folder);
            let db = Db::open(&folder.join(config::DATABASE_FILE));
            (folder, db)
        }
        Err(error) => (PathBuf::new(), Db::unavailable(error.to_string())),
    };
    let notice = imported.map(|result| match result {
        Ok(()) => Ok("The import is done.".to_owned()),
        Err(error) => Err(AppError::InvalidInput(format!(
            "The import failed, and nothing was changed: {error}"
        ))),
    });
    let has_imported = notice.is_some();
    if has_imported {
        if let Err(error) = db.with(|connection| transfer::clean_up(connection, &folder)) {
            eprintln!("Cleaning up the inbox folder failed: {error}");
        }
    }
    if let Err(error) = db.with(timers::recover) {
        eprintln!("Ending the last session failed: {error}");
    }
    if let Some(titles) = config::FIRST_GOALS {
        let now = chrono::Local::now().timestamp();
        if let Err(error) = db.with(|connection| goals::add_first(connection, titles, now)) {
            eprintln!("Adding the first goals failed: {error}");
        }
    }
    if let Ok(settings) = db.with(|connection| Settings::load(connection)) {
        app.set_theme(settings.theme.for_window());
    }
    // The window may show the pictures in the inbox, and no other files.
    if let Err(error) = app
        .asset_protocol_scope()
        .allow_directory(inbox::folder(&folder), false)
    {
        eprintln!("Pictures in the inbox can't be shown: {error}");
    }
    app.manage(DataDir(folder));
    app.manage(db);
    app.manage(github::SignIn::default());
    app.manage(Notice(Mutex::new(notice)));
    has_imported
}
