//! Keys that work everywhere, also while Logbook is in the tray.

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use ts_rs::TS;

use crate::db::Db;
use crate::error::{AppError, Result};
use crate::settings::Settings;
use crate::window;

/// Why a hotkey doesn't work.
#[derive(Debug, Default, Clone, Serialize, TS)]
#[ts(export)]
pub struct HotkeyProblems {
    pub window: Option<String>,
    pub stuck: Option<String>,
}

/// Locked during every change, so two can't mix. Changes wait for the main
/// thread, so never lock this there after the start.
struct Hotkeys(Mutex<HotkeyProblems>);

pub fn start(app: &AppHandle) {
    let settings = app
        .state::<Db>()
        .with(|connection| Settings::load(connection))
        .unwrap_or_default();
    app.manage(Hotkeys(Mutex::new(register(app, &settings))));
}

pub fn problems(app: &AppHandle) -> HotkeyProblems {
    let hotkeys = app.state::<Hotkeys>();
    let problems = hotkeys.0.lock().unwrap_or_else(PoisonError::into_inner);
    problems.clone()
}

/// Switches to the new hotkeys, or keeps the old ones if a new one can't be used.
pub fn change(app: &AppHandle, before: &Settings, after: &Settings) -> Result<()> {
    let new_window = before.window_hotkey != after.window_hotkey;
    let new_stuck = before.stuck_hotkey != after.stuck_hotkey;
    if !new_window && !new_stuck {
        return Ok(());
    }
    let hotkeys = app.state::<Hotkeys>();
    let mut problems = hotkeys.0.lock().unwrap_or_else(PoisonError::into_inner);
    release(app, before);
    *problems = register(app, after);
    // One that already didn't work must not block changing the other.
    let failed = [
        ("window_hotkey", new_window, problems.window.clone()),
        ("stuck_hotkey", new_stuck, problems.stuck.clone()),
    ];
    for (field, is_new, problem) in failed {
        if let (true, Some(message)) = (is_new, problem) {
            release(app, after);
            *problems = register(app, before);
            return Err(AppError::InvalidSetting { field, message });
        }
    }
    Ok(())
}

/// While the user presses new keys in Settings, the current ones must not act.
pub fn pause(app: &AppHandle, settings: &Settings, paused: bool) {
    let hotkeys = app.state::<Hotkeys>();
    let mut problems = hotkeys.0.lock().unwrap_or_else(PoisonError::into_inner);
    if paused {
        release(app, settings);
    } else {
        *problems = register(app, settings);
    }
}

fn register(app: &AppHandle, settings: &Settings) -> HotkeyProblems {
    HotkeyProblems {
        window: register_one(app, &settings.window_hotkey, window::toggle_focused),
        stuck: register_one(app, &settings.stuck_hotkey, open_stuck),
    }
}

/// Returns why it didn't work.
fn register_one(app: &AppHandle, keys: &str, action: fn(&AppHandle)) -> Option<String> {
    let shortcuts = app.global_shortcut();
    if keys.is_empty() || shortcuts.is_registered(keys) {
        return None;
    }
    let result = shortcuts.on_shortcut(keys, move |app, _, event| {
        if event.state == ShortcutState::Pressed {
            action(app);
        }
    });
    let error = result.err()?;
    eprintln!("The hotkey {keys} doesn't work: {error}");
    Some(format!(
        "{keys} doesn't work. Another program probably uses it already."
    ))
}

fn release(app: &AppHandle, settings: &Settings) {
    let shortcuts = app.global_shortcut();
    // Not `unregister_all`: it waits for the main thread while it holds a lock
    // that a key press on the main thread needs.
    for keys in [&settings.window_hotkey, &settings.stuck_hotkey] {
        if !keys.is_empty() && shortcuts.is_registered(keys.as_str()) {
            if let Err(error) = shortcuts.unregister(keys.as_str()) {
                eprintln!("The hotkey {keys} couldn't be released: {error}");
            }
        }
    }
}

/// Brings the window forward with the "I'm stuck" panel open.
pub fn open_stuck(app: &AppHandle) {
    window::show(app);
    let _ = app.emit("stuck", ());
}
