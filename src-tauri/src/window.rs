use tauri::{AppHandle, Manager, WebviewWindow};

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

// A window call only fails when the window is already gone, so there is
// nothing useful to do with these errors.

pub fn show(app: &AppHandle) {
    if let Some(window) = main_window(app) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// For a hotkey. A window that is open behind others comes forward first.
pub fn toggle_focused(app: &AppHandle) {
    let Some(window) = main_window(app) else {
        return;
    };
    let in_use = window.is_focused().unwrap_or(false) && window.is_visible().unwrap_or(false);
    if in_use {
        let _ = window.hide();
    } else {
        show(app);
    }
}

pub fn toggle(app: &AppHandle) {
    let Some(window) = main_window(app) else {
        return;
    };
    // Clicking the tray takes focus away first, so "focused" can't be used here.
    let on_screen = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
    if on_screen {
        let _ = window.hide();
    } else {
        show(app);
    }
}
