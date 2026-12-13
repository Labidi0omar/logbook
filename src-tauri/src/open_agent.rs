//! Opens the user's coding agent, for them to take over: Claude Code in the
//! Claude app or in a terminal, and Codex in a terminal.
//!
//! The app is opened with a link. It asks the user whether it may use the folder
//! and only fills in the request, so they still have to send it.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

use crate::ai::{cli, ProviderId};
use crate::error::{AppError, Result};
use crate::settings::Settings;
use crate::terminal;

/// Where Claude Code is opened. Without the app it is always the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ClaudeIn {
    App,
    Terminal,
}

fn uses_app(settings: &Settings, agent: ProviderId) -> bool {
    agent == ProviderId::Claude && settings.claude_in == ClaudeIn::App && app_installed()
}

pub fn available(settings: &Settings, agent: ProviderId) -> bool {
    uses_app(settings, agent) || (terminal::SUPPORTED && cli::installed(agent).is_some())
}

/// Opens the agent in the folder with a request, and says where.
///
/// The request goes through a command line or a link, so keep it short and
/// without quotes. `readable` is a folder it may read without asking, which only
/// works in a terminal.
pub fn start(
    app: &AppHandle,
    settings: &Settings,
    agent: ProviderId,
    folder: &Path,
    request: &str,
    readable: Option<&Path>,
) -> Result<ClaudeIn> {
    if !folder.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "The repo isn't at {} anymore.",
            folder.display()
        )));
    }
    if uses_app(settings, agent) {
        let folder = folder.display().to_string();
        let link = link("code/new", &[("folder", &folder), ("q", request)])?;
        app.opener().open_url(link, None::<&str>)?;
        return Ok(ClaudeIn::App);
    }
    let program = cli::installed(agent)
        .ok_or_else(|| AppError::InvalidInput(format!("{} isn't installed.", agent.name())))?;
    terminal::open(folder, &program, &args(agent, request, readable))?;
    Ok(ClaudeIn::Terminal)
}

fn args(agent: ProviderId, request: &str, readable: Option<&Path>) -> Vec<String> {
    let mut args = vec![request.to_owned()];
    if let (ProviderId::Claude, Some(readable)) = (agent, readable) {
        // This option takes everything after it, so it has to come last.
        args.extend(["--add-dir".to_owned(), readable.display().to_string()]);
    }
    args
}

/// Opens a session of Claude Code again.
pub fn resume(app: &AppHandle, settings: &Settings, folder: &Path, session: &str) -> Result<()> {
    if uses_app(settings, ProviderId::Claude) {
        let link = link("resume", &[("session", session)])?;
        app.opener().open_url(link, None::<&str>)?;
        return Ok(());
    }
    if !folder.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "This session was started in “{}”, and that folder isn't there anymore.",
            folder.display()
        )));
    }
    let claude = cli::installed(ProviderId::Claude).ok_or_else(|| {
        AppError::InvalidInput(
            "Neither the Claude app nor the “claude” command is installed. Logbook needs one of \
             them to open a session."
                .into(),
        )
    })?;
    terminal::open(
        folder,
        &claude,
        &["--resume".to_owned(), session.to_owned()],
    )
}

fn link(place: &str, values: &[(&str, &str)]) -> Result<String> {
    let link = reqwest::Url::parse_with_params(&format!("claude://{place}"), values)
        .map_err(|_| AppError::InvalidInput("That can't be opened in the Claude app.".into()))?;
    // A real plus sign is already written as %2B.
    Ok(link.as_str().replace('+', "%20"))
}

/// Whether a program answers to `claude://` links.
#[cfg(windows)]
fn app_installed() -> bool {
    use windows_sys::Win32::UI::Shell::{
        AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME,
    };
    let name: Vec<u16> = "claude\0".encode_utf16().collect();
    let mut length = 0;
    // SAFETY: `name` ends with a zero and outlives the call. Without a buffer
    // only the needed length is written.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_FRIENDLYAPPNAME,
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
        )
    };
    result >= 0 && length > 1
}

#[cfg(target_os = "macos")]
fn app_installed() -> bool {
    let home = std::env::home_dir().unwrap_or_default();
    [Path::new("/"), &home]
        .iter()
        .any(|root| root.join("Applications/Claude.app").is_dir())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn app_installed() -> bool {
    std::process::Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/claude"])
        .output()
        .is_ok_and(|output| !output.stdout.trim_ascii().is_empty())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn links_keep_every_character() {
        let values = [
            ("folder", "C:\\my code\\a+b"),
            ("q", "Is 1 & 2 = 100%?\nYes #1"),
        ];
        let link = link("code/new", &values).unwrap();
        assert!(link.starts_with("claude://code/new?folder=C%3A%5Cmy%20code%5Ca%2Bb&q=Is%201"));
        let read = reqwest::Url::parse(&link).unwrap();
        let read: Vec<_> = read.query_pairs().collect();
        for ((key, value), (read_key, read_value)) in values.iter().zip(&read) {
            assert_eq!((*key, *value), (read_key.as_ref(), read_value.as_ref()));
        }
    }

    #[test]
    fn only_claude_is_told_what_it_may_read() {
        let folder = Some(Path::new("my stuck"));
        let claude = args(ProviderId::Claude, "Help", folder);
        assert_eq!(claude, ["Help", "--add-dir", "my stuck"]);
        assert_eq!(args(ProviderId::Codex, "Help", folder), ["Help"]);
    }

    #[test]
    #[ignore = "depends on what is installed here"]
    fn the_app_is_found() {
        assert!(app_installed());
    }
}
