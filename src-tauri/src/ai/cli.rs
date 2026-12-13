//! Runs the user's own coding-agent CLI in the background, so that it can read
//! a repo but not change it. The flags are explained in DECISIONS.md.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use process_wrap::std::{ChildWrapper, CommandWrap};
use serde_json::Value;

use super::{Failure, Provider, ProviderId};
use crate::cards::clip;
use crate::config;

/// No shell, no edits: the only tools are the three that read files. Settings,
/// hooks and instructions inside the repo are ignored.
const CLAUDE_FLAGS: &[&str] = &[
    "--print",
    "--output-format",
    "json",
    "--restricted",
    "--safe-mode",
    "--strict-mcp-config",
    "--disable-slash-commands",
    "--tools",
    "Read,Grep,Glob",
    "--permission-mode",
    "dontAsk",
    "--no-session-persistence",
];

/// Codex reads files through shell commands, so its own sandbox has to keep
/// them read-only. The prompt comes from stdin (`-`, added last).
const CODEX_FLAGS: &[&str] = &[
    "exec",
    "--sandbox",
    "read-only",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--skip-git-repo-check",
    "--color",
    "never",
];

/// Set when Logbook quits, so a running CLI is stopped too.
static QUITTING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Stops running CLIs. Waits a moment for it, but never holds up quitting.
pub fn stop_all() {
    QUITTING.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(1);
    while RUNNING.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

#[derive(Debug)]
pub struct Cli {
    id: ProviderId,
    program: PathBuf,
    model: String,
    timeout: Duration,
}

impl Cli {
    pub fn find(id: ProviderId, model: &str) -> Option<Self> {
        Some(Self {
            id,
            program: find_program(id.command()?)?,
            model: model.to_owned(),
            timeout: config::AI_TIMEOUT,
        })
    }

    #[cfg(test)]
    pub fn fake(id: ProviderId, program: PathBuf, timeout: Duration) -> Self {
        Self {
            id,
            program,
            model: "some-model".into(),
            timeout,
        }
    }

    pub fn version(&self) -> Option<String> {
        let folder = std::env::temp_dir();
        let args = ["--version".to_owned()];
        let output = run(&self.program, &args, &folder, "", Duration::from_secs(10)).ok()?;
        let line = output.stdout.lines().find(|line| !line.trim().is_empty())?;
        output.ok.then(|| clip(line.trim(), 60))
    }

    fn args(&self) -> Vec<String> {
        let flags = match self.id {
            ProviderId::Codex => CODEX_FLAGS,
            _ => CLAUDE_FLAGS,
        };
        let mut args: Vec<String> = flags.iter().map(|flag| (*flag).to_owned()).collect();
        if !self.model.is_empty() {
            args.extend(["--model".to_owned(), self.model.clone()]);
        }
        if self.id == ProviderId::Codex {
            args.push("-".to_owned());
        }
        args
    }
}

impl Provider for Cli {
    fn id(&self) -> ProviderId {
        self.id
    }

    fn reads_repo(&self) -> bool {
        true
    }

    fn ask(&self, folder: &Path, prompt: &str) -> Result<String, Failure> {
        let output = run(&self.program, &self.args(), folder, prompt, self.timeout)
            .map_err(|problem| Failure::new(problem.message(self.id, self.timeout), ""))?;
        let everything = format!("{}\n{}", output.stdout, output.stderr);

        // Claude wraps its answer, and reports its own errors the same way.
        let wrapped: Option<Value> = serde_json::from_str(&output.stdout).ok();
        let result = wrapped.as_ref().and_then(|w| w["result"].as_str());
        let failed = !output.ok || wrapped.as_ref().is_some_and(|w| w["is_error"] == true);
        if failed {
            let name = self.id.name();
            if everything.contains("Not logged in") || everything.contains("/login") {
                let how = match self.id {
                    ProviderId::Codex => "Run “codex login” in a terminal",
                    _ => "Press “Sign in” in Settings, under AI notes",
                };
                return Err(Failure::new(
                    format!("{name} isn't signed in. {how}, then try again."),
                    everything,
                ));
            }
            let last_line = |text: &str| {
                let line = text.lines().rev().find(|line| !line.trim().is_empty());
                line.map(|line| clip(line.trim(), 200))
            };
            let reason = result
                .and_then(last_line)
                .or_else(|| last_line(&output.stderr))
                .or_else(|| last_line(&output.stdout))
                .unwrap_or_else(|| "it stopped without saying why".to_owned());
            return Err(Failure::new(format!("{name} failed: {reason}"), everything));
        }
        Ok(result.map_or(output.stdout.clone(), str::to_owned))
    }
}

struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

enum Problem {
    NotStarted(std::io::Error),
    TimedOut,
    Quitting,
}

impl Problem {
    fn message(&self, id: ProviderId, timeout: Duration) -> String {
        let name = id.name();
        match self {
            Self::NotStarted(error) => format!("Couldn't start {name}: {error}"),
            Self::TimedOut => format!("{name} took longer than {} seconds.", timeout.as_secs()),
            Self::Quitting => "Logbook was closed.".to_owned(),
        }
    }
}

/// Runs a program without a shell and without a window. On a timeout the
/// program and everything it started are stopped.
fn run(
    program: &Path,
    args: &[String],
    folder: &Path,
    input: &str,
    timeout: Duration,
) -> Result<Output, Problem> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(folder)
        .env("PATH", search_path(program))
        // Keeps Windows from running a program that lies in the repo itself.
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut command = CommandWrap::from(command);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.wrap(process_wrap::std::CreationFlags(CREATE_NO_WINDOW));
        command.wrap(process_wrap::std::JobObject);
    }
    #[cfg(unix)]
    command.wrap(process_wrap::std::ProcessGroup::leader());

    RUNNING.fetch_add(1, Ordering::SeqCst);
    let result = command
        .spawn()
        .map_err(Problem::NotStarted)
        .and_then(|mut child| {
            let result = follow(child.as_mut(), input, timeout);
            // Also after a normal end: it may have left something running.
            let _ = child.start_kill();
            let _ = child.wait();
            result
        });
    RUNNING.fetch_sub(1, Ordering::SeqCst);
    result
}

fn follow(child: &mut dyn ChildWrapper, input: &str, timeout: Duration) -> Result<Output, Problem> {
    // Each pipe has its own thread: a full one would otherwise stop the program.
    if let Some(mut stdin) = child.stdin().take() {
        let input = input.to_owned();
        std::thread::spawn(move || {
            // This fails if the program ends without reading, which is fine.
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let stdout = child.stdout().take().map(read_all);
    let stderr = child.stderr().take().map(read_all);

    let deadline = Instant::now() + timeout;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {}
            Err(error) => return Err(Problem::NotStarted(error)),
        }
        if quitting() {
            return Err(Problem::Quitting);
        }
        if Instant::now() >= deadline {
            return Err(Problem::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Something the program left behind could hold a pipe open forever.
    let text = |pipe: Option<mpsc::Receiver<String>>| {
        pipe.and_then(|text| text.recv_timeout(Duration::from_secs(2)).ok())
            .unwrap_or_default()
    };
    Ok(Output {
        ok,
        stdout: text(stdout),
        stderr: text(stderr),
    })
}

fn read_all(pipe: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe
            .take(config::AI_MAX_OUTPUT_BYTES)
            .read_to_end(&mut bytes);
        let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receiver
}

/// Where the CLIs are usually installed. An app that isn't started from a
/// terminal often gets a shorter PATH than the user has there.
fn usual_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(roaming) = std::env::var_os("APPDATA") {
        folders.push(PathBuf::from(roaming).join("npm"));
    }
    if let Some(home) = std::env::home_dir() {
        for folder in [".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin"] {
            folders.push(home.join(folder));
        }
    }
    #[cfg(unix)]
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    folders
}

fn search_folders() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    // A relative entry would depend on the folder Logbook was started in.
    std::env::split_paths(&path)
        .chain(usual_folders())
        .filter(|folder| folder.is_absolute())
        .collect()
}

/// Whether the user is signed in. Only Claude Code can be asked.
pub fn signed_in(id: ProviderId) -> Option<bool> {
    if id != ProviderId::Claude {
        return None;
    }
    let args = ["auth", "status"].map(str::to_owned);
    let timeout = Duration::from_secs(10);
    let output = run(&installed(id)?, &args, &std::env::temp_dir(), "", timeout).ok()?;
    // An older version may not know this, or say it differently.
    let status: Value = serde_json::from_str(&output.stdout).ok()?;
    status["loggedIn"].as_bool()
}

/// Opens Claude Code's own sign-in, and waits until the user is done. It runs in
/// a terminal window, because it may ask for a code there. Logbook never sees
/// the account.
pub fn sign_in(id: ProviderId) -> crate::error::Result<()> {
    let failed = |text: &str| Err(crate::error::AppError::InvalidInput(text.into()));
    let program = match id {
        ProviderId::Claude => installed(id),
        _ => None,
    };
    let Some(program) = program else {
        return failed("Only Claude Code can be signed in from here, and only if it's installed.");
    };
    if signed_in(id) == Some(true) {
        return Ok(());
    }
    let folder = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
    crate::terminal::open(&folder, &program, &["auth".into(), "login".into()])?;
    let deadline = Instant::now() + config::SIGN_IN_TIMEOUT;
    while Instant::now() < deadline && !quitting() {
        std::thread::sleep(Duration::from_secs(2));
        if signed_in(id) == Some(true) {
            return Ok(());
        }
    }
    failed("Claude Code still isn't signed in. Finish it in the browser, or try again.")
}

/// Runs one of the CLI's own commands, such as `codex mcp add`.
pub fn call(id: ProviderId, args: &[&str]) -> crate::error::Result<()> {
    let name = id.name();
    let failed = crate::error::AppError::InvalidInput;
    let program = installed(id).ok_or_else(|| failed(format!("{name} isn't installed.")))?;
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let timeout = Duration::from_secs(30);
    let output = run(&program, &args, &std::env::temp_dir(), "", timeout)
        .map_err(|problem| failed(problem.message(id, timeout)))?;
    if output.ok {
        return Ok(());
    }
    let reason = output
        .stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty());
    Err(failed(format!(
        "{name} refused: {}",
        clip(reason.unwrap_or("it didn't say why").trim(), 200)
    )))
}

/// Where the CLI of this provider is.
pub fn installed(id: ProviderId) -> Option<PathBuf> {
    find_program(id.command()?)
}

fn find_program(name: &str) -> Option<PathBuf> {
    find_in(&search_folders(), name)
}

/// npm installs a `.cmd` next to every `.ps1`, so looking for both isn't needed.
fn find_in(folders: &[PathBuf], name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    folders.iter().find_map(|folder| {
        endings
            .iter()
            .map(|ending| folder.join(format!("{name}{ending}")))
            .find(|file| file.is_file())
    })
}

/// The program's own folder comes first, because npm puts `node` there.
fn search_path(program: &Path) -> OsString {
    let own = program.parent().map(Path::to_path_buf);
    std::env::join_paths(own.into_iter().chain(search_folders()))
        .unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub mod tests {
    use super::*;

    /// A fake CLI. Its body is a batch file on Windows and a shell script elsewhere.
    pub fn script(folder: &Path, windows: &str, unix: &str) -> PathBuf {
        if cfg!(windows) {
            let file = folder.join("fake.cmd");
            std::fs::write(&file, format!("@echo off\r\n{windows}\r\n")).unwrap();
            file
        } else {
            let file = folder.join("fake");
            std::fs::write(&file, format!("#!/bin/sh\n{unix}\n")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            file
        }
    }

    fn ask(folder: &Path, id: ProviderId, windows: &str, unix: &str) -> Result<String, Failure> {
        let program = script(folder, windows, unix);
        Cli::fake(id, program, Duration::from_secs(20)).ask(folder, "the prompt & \"more\" %PATH%")
    }

    #[test]
    fn passes_the_prompt_through_stdin_and_the_flags_as_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let answer = ask(
            dir.path(),
            ProviderId::Codex,
            "echo %*\r\nfindstr .*",
            "echo \"$@\"\ncat",
        )
        .unwrap();
        assert!(answer.contains("read-only"), "{answer}");
        assert!(answer.contains("some-model"), "{answer}");
        assert!(answer.contains("the prompt & \"more\" %PATH%"), "{answer}");
    }

    #[test]
    fn unwraps_claudes_answer_and_errors() {
        let dir = tempfile::tempdir().unwrap();
        let say = |json: &str| {
            std::fs::write(dir.path().join("answer.txt"), json).unwrap();
            ask(
                dir.path(),
                ProviderId::Claude,
                "type answer.txt",
                "cat answer.txt",
            )
        };
        let answer = say(r#"{"is_error": false, "result": "{\"doing\": \"x\"}"}"#).unwrap();
        assert_eq!(answer, r#"{"doing": "x"}"#);
        let failure = say(r#"{"is_error": true, "result": "Not logged in · Please run /login"}"#);
        let message = failure.unwrap_err().message;
        assert!(message.contains("Sign in"), "{message}");
        let failure = say(r#"{"is_error": true, "result": "Usage limit reached"}"#);
        let message = failure.unwrap_err().message;
        assert_eq!(message, "Claude Code failed: Usage limit reached");
    }

    #[test]
    fn a_crash_is_reported_with_its_last_line() {
        let dir = tempfile::tempdir().unwrap();
        let failure = ask(
            dir.path(),
            ProviderId::Codex,
            "echo unknown option 1>&2\r\nexit /b 2",
            "echo 'unknown option' >&2\nexit 2",
        )
        .unwrap_err();
        assert_eq!(failure.message, "Codex failed: unknown option");
    }

    #[test]
    fn a_timeout_stops_everything_the_program_started() {
        let dir = tempfile::tempdir().unwrap();
        // The program waits for a child that writes a file after 3 seconds.
        let program = script(
            dir.path(),
            "cmd /c \"ping -n 4 127.0.0.1 >nul & echo late > late.txt\"",
            "sh -c 'sleep 3; echo late > late.txt'",
        );
        let started = Instant::now();
        let cli = Cli::fake(ProviderId::Claude, program, Duration::from_secs(1));
        let failure = cli.ask(dir.path(), "").unwrap_err();
        assert_eq!(failure.message, "Claude Code took longer than 1 seconds.");
        assert!(started.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_secs(4));
        assert!(!dir.path().join("late.txt").exists());
    }

    #[test]
    fn finds_a_program_by_folder_order() {
        let dir = tempfile::tempdir().unwrap();
        let folders = ["a", "b"].map(|name| dir.path().join(name));
        for folder in &folders {
            std::fs::create_dir(folder).unwrap();
        }
        assert_eq!(find_in(&folders, "fake"), None);
        let second = script(&folders[1], "", "");
        assert_eq!(find_in(&folders, "fake"), Some(second));
        let first = script(&folders[0], "", "");
        assert_eq!(find_in(&folders, "fake"), Some(first));
    }
}
