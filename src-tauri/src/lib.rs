mod ai;
mod backup;
mod cards;
mod changes;
mod commands;
mod config;
mod days;
mod db;
mod error;
mod git;
mod goals;
mod history;
mod hotkeys;
mod inbox;
mod inbox_watch;
mod projects;
mod scanner;
mod search;
mod sessions;
mod settings;
mod status;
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
            commands::hotkey_problems,
            commands::pause_hotkeys,
            commands::stuck_situation,
            commands::copy_stuck,
            commands::open_stuck,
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
            // Without a tray there would be no way back to a hidden window, so
            // closing it then quits as in any other app.
            if tray_works {
                if let Some(window) = app.get_webview_window("main") {
                    let hidden = window.clone();
                    window.on_window_event(move |event| {
                        if let WindowEvent::CloseRequested { api, .. } = event {
                            api.prevent_close();
                            let _ = hidden.hide();
                        }
                    });
                }
            }
            // After an import the window was open, whatever the app was started with.
            let hidden = std::env::args().any(|arg| arg == config::HIDDEN_ARG);
            app.manage(StartHidden(hidden && tray_works && !imported));
            scanner::start(app.handle())?;
            hotkeys::start(app.handle());
            inbox_watch::start(app.handle())?;
            backup::start(app.handle())?;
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
    app.manage(Notice(Mutex::new(notice)));
    has_imported
}
