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

/// Gives the title bar the color of the page under it. Windows 11 can do this;
/// older versions keep their own light or dark bar.
#[cfg(windows)]
pub fn match_title_bar(window: &WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    };

    let Ok(handle) = window.hwnd() else { return };
    let dark = matches!(window.theme(), Ok(tauri::Theme::Dark));
    // --color-paper and --color-ink in src/styles/tokens.css, as 0xBBGGRR.
    let (paper, ink): (u32, u32) = if dark {
        (0x1d_1e_1d, 0xee_f1_f1)
    } else {
        (0xfa_fb_fb, 0x1f_21_1f)
    };
    for (attribute, color) in [(DWMWA_CAPTION_COLOR, paper), (DWMWA_TEXT_COLOR, ink)] {
        // SAFETY: the handle is of a window that lives as long as this borrow,
        // and the size is that of the color the pointer points to.
        unsafe {
            DwmSetWindowAttribute(
                handle.0.cast(),
                attribute as u32,
                std::ptr::from_ref(&color).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn match_title_bar(_window: &WebviewWindow) {}
