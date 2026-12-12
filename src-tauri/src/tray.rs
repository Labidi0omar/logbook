use std::sync::{Mutex, PoisonError};

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Wry};

use crate::projects::Tracking;
use crate::status::Status;
use crate::{hotkeys, scanner, window};

const TRAY_ID: &str = "main";
const START_PREFIX: &str = "start:";

/// The session entries now in the menu, as id and label.
#[derive(Default)]
struct Shown(Mutex<Vec<(String, String)>>);

pub fn create(app: &App) -> tauri::Result<()> {
    app.manage(Shown::default());
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Logbook")
        .menu(&menu(app.handle(), &[])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => window::show(app),
            "stuck" => hotkeys::open_stuck(app),
            "quit" => app.exit(0),
            id => {
                let project = id.strip_prefix(START_PREFIX).and_then(|id| id.parse().ok());
                change_session(app, project);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Starts a session on a project, or stops the running one. Not on the thread
/// that draws the window.
fn change_session(app: &AppHandle, project: Option<i64>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let result = match project {
            Some(id) => scanner::start_session(&app, id),
            None => scanner::stop_session(&app),
        };
        if let Err(error) = result {
            eprintln!("Changing the session failed: {error}");
        }
    });
}

fn menu(app: &AppHandle, sessions: &[(String, String)]) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for (id, label) in sessions {
        // "&" marks a keyboard shortcut in a menu; doubled it is just an "&".
        let item = MenuItemBuilder::with_id(id, label.replace('&', "&&")).build(app)?;
        menu = menu.item(&item);
    }
    if !sessions.is_empty() {
        menu = menu.separator();
    }
    menu.text("open", "Open Logbook")
        .text("stuck", "I'm stuck…")
        .separator()
        .text("quit", "Quit")
        .build()
}

/// Puts the streak and today's time in the tooltip, and the projects in the menu.
pub fn show_numbers(app: &AppHandle, tracking: &Tracking) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let minutes = tracking.today_seconds / 60;
    let days = if tracking.streak == 1 { "day" } else { "days" };
    let text = format!(
        "Logbook\nStreak: {} {days}\nToday: {} h {:02} min",
        tracking.streak,
        minutes / 60,
        minutes % 60
    );
    let _ = tray.set_tooltip(Some(text));

    let running = tracking.timer.map(|timer| timer.project_id);
    let name = |id| tracking.projects.iter().find(|project| project.id == id);
    let mut sessions = Vec::new();
    if let Some(project) = running.and_then(name) {
        sessions.push(("stop".to_owned(), format!("Stop {}", project.name)));
    }
    for project in &tracking.projects {
        if project.status == Status::Active && Some(project.id) != running {
            let id = format!("{START_PREFIX}{}", project.id);
            sessions.push((id, format!("Start {}", project.name)));
        }
    }
    // Only when it differs: replacing a menu closes it if it is open.
    let shown = app.state::<Shown>();
    let mut shown = shown.0.lock().unwrap_or_else(PoisonError::into_inner);
    if *shown != sessions {
        if let Ok(menu) = menu(app, &sessions) {
            let _ = tray.set_menu(Some(menu));
        }
        *shown = sessions;
    }
}
