//! Opens a new terminal window with a program in it, for the user to take over.

use std::path::Path;

use crate::error::{AppError, Result};

/// Whether this works on this system.
// FUTURE: Terminal.app on macOS, and the many terminals on Linux.
pub const SUPPORTED: bool = cfg!(windows);

/// No shell ever reads `args`. They still can't hold a `"`: on their way through
/// Windows Terminal or PowerShell it could be lost.
#[cfg(windows)]
pub fn open(folder: &Path, program: &Path, args: &[String]) -> Result<()> {
    use std::io::ErrorKind;
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

    if args.iter().any(|arg| arg.contains('"')) {
        return Err(AppError::InvalidInput("That can't be opened.".into()));
    }
    match windows_terminal(folder, program, args).spawn() {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => eprintln!("Windows Terminal didn't start: {error}"),
    }
    powershell(folder, program, args, true)?
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
pub fn open(_: &Path, _: &Path, _: &[String]) -> Result<()> {
    Err(AppError::InvalidInput(
        "Opening a terminal only works on Windows so far.".into(),
    ))
}

#[cfg(windows)]
fn windows_terminal(folder: &Path, program: &Path, args: &[String]) -> std::process::Command {
    // It starts another command at every ";", also inside an argument.
    let escape = |text: &str| text.replace(';', "\\;");
    let mut command = std::process::Command::new("wt.exe");
    command
        .args(["--window", "new", "new-tab", "--startingDirectory"])
        .arg(escape(&folder.display().to_string()))
        .arg(escape(&program.display().to_string()))
        .args(args.iter().map(|arg| escape(arg)));
    command
}

/// The command line is always the same. What differs goes in through variables,
/// so PowerShell never reads it as code.
#[cfg(windows)]
fn powershell(
    folder: &Path,
    program: &Path,
    args: &[String],
    stay: bool,
) -> Result<std::process::Command> {
    let mut command = std::process::Command::new("powershell.exe");
    command.arg("-NoLogo");
    if stay {
        // Otherwise an error would close the window before it can be read.
        command.arg("-NoExit");
    }
    command
        .args([
            "-Command",
            "$list = ConvertFrom-Json $env:LOGBOOK_ARGS; & $env:LOGBOOK_PROGRAM @list",
        ])
        .env("LOGBOOK_PROGRAM", program)
        .env("LOGBOOK_ARGS", serde_json::to_string(args)?)
        .current_dir(folder);
    Ok(command)
}

#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::ai::cli::tests::script;

    #[test]
    fn powershell_passes_everything_on_unread() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("it's; a $(repo) & more");
        std::fs::create_dir(&folder).unwrap();
        let program = script(&folder, "echo [%~1] [%~2]\r\ncd", "");
        let args = ["Read C:\\a b\\c.md; $(1+1) x".into(), "--add-dir".into()];
        let output = powershell(&folder, &program, &args, false)
            .unwrap()
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let expected = "[Read C:\\a b\\c.md; $(1+1) x] [--add-dir]";
        assert!(text.contains(expected), "{text}");
        assert!(text.contains("a $(repo) & more"), "{text}");
    }

    #[test]
    fn windows_terminal_gets_one_command() {
        let args = ["a; b".into()];
        let command = windows_terminal(Path::new("C:\\x;y"), Path::new("p.exe"), &args);
        let sent: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            sent[3..],
            ["--startingDirectory", "C:\\x\\;y", "p.exe", "a\\; b"]
        );
    }
}
