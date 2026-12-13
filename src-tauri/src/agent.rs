//! The part of Logbook that an AI starts: `logbook agent <folder> <what>`.
//!
//! - `mcp` offers the `log_work` and `add_project` tools, over stdin and stdout.
//! - `start` and `stop` are hooks. At the start of a session the AI hears about
//!   the tool. When it ends a turn and files changed since its last report, it
//!   is asked once to report.
//!
//! No window opens, and repos are only read.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{Days, Local, NaiveDate, Utc};
use git2::{DiffOptions, Oid, Repository};
use serde_json::{json, Value};

use crate::bridge::{Addition, Bridge, Linked, Seen, Session};
use crate::entries::{Logged, WorkState};
use crate::error::{AppError, Result};
use crate::projects;

/// Newest first.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn run(args: &[String]) -> Result<()> {
    let [folder, what, ..] = args else {
        return Err(AppError::InvalidInput(
            "Logbook's AI tool needs a folder and what to do.".into(),
        ));
    };
    let bridge = Bridge::new(PathBuf::from(folder));
    match what.as_str() {
        "mcp" => serve(&bridge, io::stdin().lock(), io::stdout().lock()),
        hook => {
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            let input: Value = serde_json::from_str(&input)?;
            let answer = match hook {
                "start" => on_start(&bridge, &input)?,
                "stop" => on_stop(&bridge, &input)?,
                _ => None,
            };
            if let Some(answer) = answer {
                writeln!(io::stdout(), "{answer}")?;
            }
            Ok(())
        }
    }
}

// ---- Which repos a session is about ----

struct Place {
    linked: Linked,
    /// Where the files are. Not the linked folder in a worktree.
    folder: PathBuf,
}

/// The linked repo that the folder is in, or else the ones inside the folder.
fn places(linked: Vec<Linked>, folder: &Path) -> Vec<Place> {
    if let Some((main, work)) = repo_at(folder) {
        for linked in &linked {
            if repo_at(Path::new(&linked.path)).is_some_and(|(other, _)| other == main) {
                return vec![Place {
                    linked: linked.clone(),
                    folder: work,
                }];
            }
        }
    }
    let Ok(folder) = dunce::canonicalize(folder) else {
        return Vec::new();
    };
    linked
        .into_iter()
        .filter(|linked| Path::new(&linked.path).starts_with(&folder))
        .map(|linked| Place {
            folder: PathBuf::from(&linked.path),
            linked,
        })
        .collect()
}

/// The folder where git keeps the repo, shared between worktrees, and the one
/// with the files.
fn repo_at(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let repo = Repository::discover(folder).ok()?;
    let main = dunce::canonicalize(repo.commondir()).ok()?;
    let work = dunce::canonicalize(repo.workdir()?).ok()?;
    Some((main, work))
}

/// The repo that the folder is in, as Logbook would link it: not a worktree, and
/// not a home folder that happens to be a repo.
pub fn main_repo(folder: &Path) -> Option<String> {
    let (main, _) = repo_at(folder)?;
    let work = Repository::open(main).ok()?.workdir()?.to_owned();
    let work = dunce::canonicalize(work).ok()?;
    let home = std::env::home_dir().and_then(|home| dunce::canonicalize(home).ok());
    (home.as_ref() != Some(&work)).then(|| work.display().to_string())
}

/// Changes when a file that git would track does, but not when the same files
/// are committed.
fn look_at(folder: &Path, base: Option<&str>) -> Result<Seen> {
    let repo = Repository::open(folder)?;
    let head = || Some(repo.head().ok()?.peel_to_commit().ok()?.id());
    // A commit can be gone after a cleanup.
    let base = base
        .and_then(|base| Oid::from_str(base).ok())
        .filter(|base| repo.find_commit(*base).is_ok())
        .or_else(head);
    let tree = base.map(|id| repo.find_commit(id)?.tree()).transpose()?;
    let mut options = DiffOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .ignore_submodules(true);
    let diff = repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut options))?;
    let mut hasher = DefaultHasher::new();
    for delta in diff.deltas() {
        let Some(path) = delta.new_file().path() else {
            continue;
        };
        path.hash(&mut hasher);
        if let Ok(data) = folder.join(path).metadata() {
            data.len().hash(&mut hasher);
            let modified = data.modified().ok();
            let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            modified.hash(&mut hasher);
        }
    }
    Ok(Seen {
        base: base.map(|id| id.to_string()).unwrap_or_default(),
        files: format!("{:x}", hasher.finish()),
    })
}

/// Notes what the files look like now. Returns whether they changed since the
/// last time. The first time there is nothing to compare with.
fn look_again(session: &mut Session, place: &Place) -> Result<bool> {
    let key = place.folder.display().to_string();
    let before = session.repos.get(&key).cloned();
    let now = look_at(
        &place.folder,
        before.as_ref().map(|seen| seen.base.as_str()),
    )?;
    let changed = before.is_some_and(|before| before.files != now.files);
    session.repos.insert(key, now);
    Ok(changed)
}

// ---- Hooks ----

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn names(places: &[&Place]) -> String {
    let names: Vec<String> = places
        .iter()
        .map(|place| format!("“{}” ({})", place.linked.project, place.folder.display()))
        .collect();
    names.join(", ")
}

/// Without this, every session would find its own name for the same thing.
fn known_features(places: &[Place]) -> String {
    let [place] = places else {
        return String::new();
    };
    if place.linked.features.is_empty() {
        return String::new();
    }
    format!(
        " Features logged so far, with their state, and what the user planned: {}. If you work on \
         one of them, use exactly that name in log_work, without the state.",
        place.linked.features.join("; ")
    )
}

fn on_start(bridge: &Bridge, input: &Value) -> Result<Option<Value>> {
    let folder = Path::new(text(input, "cwd"));
    let places = places(bridge.linked(), folder);
    if places.is_empty() {
        return Ok(main_repo(folder)
            .filter(|repo| !bridge.declined().contains(repo))
            .map(|repo| offer(&repo)));
    }
    let id = text(input, "session_id");
    let mut session = bridge.session(id).unwrap_or_else(|| Session {
        since: Utc::now().timestamp(),
        ..Session::default()
    });
    for place in &places {
        // After a pause, changes that weren't reported yet still count.
        if !session
            .repos
            .contains_key(&place.folder.display().to_string())
        {
            // A repo that can't be read must not keep the others out.
            let _ = look_again(&mut session, place);
        }
    }
    bridge.save_session(id, &session)?;
    Ok(Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": format!(
                "The user keeps a history of their projects in Logbook. It covers {}. \
                 Each time you finish a piece of work that changed files there, call Logbook's \
                 log_work tool before your final answer. Pass session: \"{id}\".{}",
                names(&places.iter().collect::<Vec<_>>()),
                known_features(&places)
            ),
        }
    })))
}

/// For a repo that Logbook doesn't know yet.
fn offer(repo: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": format!(
                "The user keeps a history of their projects in Logbook. The repo {repo} isn't in \
                 it yet. If you change files there in this session, ask the user once, at the end \
                 of your answer, whether to add it to Logbook. After their answer call Logbook's \
                 add_project tool, also if they say no, so that nobody asks again. If they say \
                 yes, then report the work with log_work."
            ),
        }
    })
}

fn on_stop(bridge: &Bridge, input: &Value) -> Result<Option<Value>> {
    // Already asked in this turn.
    if input["stop_hook_active"] == true {
        return Ok(None);
    }
    let places = places(bridge.linked(), Path::new(text(input, "cwd")));
    if places.is_empty() {
        return Ok(None);
    }
    let id = text(input, "session_id");
    let mut session = bridge.session(id).unwrap_or_else(|| Session {
        since: Utc::now().timestamp(),
        ..Session::default()
    });
    let mut changed = Vec::new();
    for place in &places {
        if look_again(&mut session, place).unwrap_or(false) {
            changed.push(place);
        }
    }
    // Saved before asking, so the same changes are never asked about twice.
    bridge.save_session(id, &session)?;
    if changed.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "Stop",
            "additionalContext": format!(
                "Files changed in {} since the last report to Logbook. If you changed them, \
                 call Logbook's log_work tool now, once per feature, with session: \"{id}\". \
                 For a feature you already reported, use the same feature name: that updates it. \
                 Then end with one short line and don't repeat your answer. If the changes \
                 aren't yours, do nothing.",
                names(&changed)
            ),
        }
    })))
}

// ---- The tool ----

fn serve(bridge: &Bridge, input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut source = "other";
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            let error = json!({"code": -32700, "message": "That isn't JSON."});
            let answer = json!({"jsonrpc": "2.0", "id": null, "error": error});
            writeln!(output, "{answer}")?;
            output.flush()?;
            continue;
        };
        // Without an id it is a notification, and those get no answer.
        let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
            continue;
        };
        let params = &message["params"];
        let answer = match text(&message, "method") {
            "initialize" => {
                let client = text(&params["clientInfo"], "name").to_lowercase();
                source = match () {
                    () if client.contains("claude") => "claude",
                    () if client.contains("codex") => "codex",
                    () => "other",
                };
                let wanted = text(params, "protocolVersion");
                let version = PROTOCOLS.iter().find(|known| **known == wanted);
                Ok(json!({
                    "protocolVersion": version.unwrap_or(&PROTOCOLS[0]),
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "logbook", "version": env!("CARGO_PKG_VERSION")},
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": [log_tool(), add_tool()]})),
            "tools/call" if matches!(text(params, "name"), "log_work" | "add_project") => {
                let arguments = &params["arguments"];
                let result = match text(params, "name") {
                    "add_project" => add_project(bridge, arguments),
                    _ => log_work(bridge, source, arguments),
                };
                let (said, failed) = match result {
                    Ok(said) => (said, false),
                    Err(error) => (error.to_string(), true),
                };
                Ok(json!({"content": [{"type": "text", "text": said}], "isError": failed}))
            }
            "tools/call" => Err((-32602, "There is no such tool.")),
            _ => Err((-32601, "Logbook doesn't know that method.")),
        };
        let answer = match answer {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => {
                let error = json!({"code": code, "message": message});
                json!({"jsonrpc": "2.0", "id": id, "error": error})
            }
        };
        writeln!(output, "{answer}")?;
        output.flush()?;
    }
    Ok(())
}

fn add_tool() -> Value {
    json!({
        "name": "add_project",
        "title": "Add project",
        "description": "Adds a git repo to the user's projects in Logbook, or notes that they \
            don't want it there. Always ask the user first, and call this after their answer. \
            If they told you to add it, that is their answer.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "folder": {
                    "type": "string",
                    "description": "Absolute path of the repo."
                },
                "agreed": {
                    "type": "boolean",
                    "description": "true: the user said yes. false: they said no, and nobody \
                        asks about this repo again."
                },
                "name": {
                    "type": "string",
                    "description": "What the user calls the project. For example: Trail map. If \
                        a project with that name exists, the repo is added to it. Leave it out \
                        to use the folder's name."
                }
            },
            "required": ["folder", "agreed"]
        },
        "_meta": {"anthropic/alwaysLoad": true},
        "annotations": {
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false
        }
    })
}

fn add_project(bridge: &Bridge, arguments: &Value) -> Result<String> {
    let wrong = |text: &str| Err(AppError::InvalidInput(text.into()));
    let folder = text(arguments, "folder").trim();
    if folder.is_empty() {
        return wrong("“folder” is missing.");
    }
    let Some(agreed) = arguments["agreed"].as_bool() else {
        return wrong("“agreed” is true or false: what the user answered.");
    };
    let Some(repo) = main_repo(Path::new(folder)) else {
        return wrong(
            "That folder isn't a git repo, and Logbook only follows repos. Ask the user whether \
             to run “git init” there, and then call this again. Never do it without asking.",
        );
    };
    if let [place] = places(bridge.linked(), Path::new(&repo)).as_slice() {
        if place.linked.path == repo {
            return Ok(format!(
                "It is already in Logbook, as “{}”.",
                place.linked.project
            ));
        }
    }
    bridge.set_declined(&repo, !agreed)?;
    if !agreed {
        return Ok("Noted. Don't ask about this repo again, and don't log work in it.".into());
    }
    let name = match text(arguments, "name").trim() {
        "" => Path::new(&repo)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        name => name.to_owned(),
    };
    let name = projects::valid_name(&name)?.to_owned();
    let said = format!(
        "Added “{name}” to Logbook. Now report what you did in this session with log_work. Then \
         tell the user that Logbook can also fill in what happened before today: open the \
         project, then History, and press “Fill in from the beginning”."
    );
    bridge.add(&Addition { path: repo, name })?;
    Ok(said)
}

fn log_tool() -> Value {
    json!({
        "name": "log_work",
        "title": "Log work",
        "description": "Adds what you did to the user's project history in Logbook. \
            Call it after each piece of work that changed files, once per feature. Calling it \
            again with the same feature in the same session replaces the earlier report, so \
            describe the feature as it is now and not only your last change. The user reads this \
            weeks later instead of the chat, and may not read code: use short, plain sentences.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "folder": {
                    "type": "string",
                    "description": "Absolute path of the repo you worked in."
                },
                "feature": {
                    "type": "string",
                    "description": "Name of the feature or fix in 2 to 6 words, as the user \
                        would call it. For example: Dark mode, Login with Google."
                },
                "state": {
                    "type": "string",
                    "enum": ["works", "untested", "unfinished", "broken"],
                    "description": "works: only if you ran it and saw it work. untested: it is \
                        complete, but nobody tried it. unfinished: parts are missing. broken: it \
                        doesn't work now."
                },
                "kind": {
                    "type": "string",
                    "enum": ["main", "cool", "part", "fix"],
                    "description": "The feature's tag in the user's plan. main: the project \
                        needs it. cool: nice to have. part: a whole new part of the project. \
                        fix: it repairs or cleans up something. A tag the user chose stays."
                },
                "did": {
                    "type": "string",
                    "description": "What changed for someone using the project, in 1 to 3 \
                        sentences. Name files only if that helps."
                },
                "broken": {
                    "type": "string",
                    "description": "Known problems. Leave it out if there are none."
                },
                "next": {
                    "type": "string",
                    "description": "The next concrete step. Leave it out if there is none."
                },
                "session": {
                    "type": "string",
                    "description": "The session id Logbook gave you, if it did. For an old chat, \
                        the id of that chat."
                },
                "day": {
                    "type": "string",
                    "description": "Only for work from an earlier day, when you fill in the \
                        history afterwards: that day, as YYYY-MM-DD. Leave it out otherwise."
                }
            },
            "required": ["folder", "feature", "state", "kind", "did"]
        },
        // Claude Code otherwise loads a tool only when it looks for one.
        "_meta": {"anthropic/alwaysLoad": true},
        "annotations": {
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false
        }
    })
}

fn log_work(bridge: &Bridge, source: &str, arguments: &Value) -> Result<String> {
    let given = |key: &str| text(arguments, key).trim().to_owned();
    for key in ["folder", "feature", "did"] {
        if given(key).is_empty() {
            return Err(AppError::InvalidInput(format!("“{key}” is missing.")));
        }
    }
    let state: WorkState = serde_json::from_value(arguments["state"].clone()).map_err(|_| {
        AppError::InvalidInput("“state” is works, untested, unfinished or broken.".into())
    })?;

    // Not worth losing a report over.
    let kind = serde_json::from_value(arguments["kind"].clone()).ok();

    let day = match given("day").as_str() {
        "" => None,
        text => Some(past_day(text)?),
    };
    let mut places = places(bridge.linked(), Path::new(&given("folder")));
    let place = match (places.pop(), places.is_empty()) {
        (Some(place), true) => place,
        (Some(_), false) => {
            return Err(AppError::InvalidInput(
                "There are several projects in that folder. Pass the folder of one repo.".into(),
            ))
        }
        (None, _) => {
            let repo = main_repo(Path::new(&given("folder")));
            let declined = repo.is_some_and(|repo| bridge.declined().contains(&repo));
            return Err(AppError::InvalidInput(if declined {
                "The user doesn't want this repo in Logbook. Don't try again.".into()
            } else {
                "That folder isn't in Logbook yet. Ask the user once whether to add it, and call \
                 add_project with their answer. If they said yes, call log_work again."
                    .into()
            }));
        }
    };

    if day.is_some() {
        // Old work has nothing to do with the changes in this session.
        let session = Some(given("session")).filter(|id| !id.is_empty());
        let now = Utc::now().timestamp();
        bridge.report(&Logged {
            repo: place.linked.path,
            session: session.unwrap_or_else(|| "past".into()),
            source: source.to_owned(),
            feature: given("feature"),
            state,
            kind,
            did: given("did"),
            broken: given("broken"),
            next: given("next"),
            since: now,
            at: now,
            day,
        })?;
        return Ok(format!(
            "Saved to the history of “{}”.",
            place.linked.project
        ));
    }
    let id = Some(given("session"))
        .filter(|id| !id.is_empty())
        .or_else(|| std::env::var("CLAUDE_CODE_SESSION_ID").ok())
        // One server runs per session.
        .unwrap_or_else(|| format!("process-{}", std::process::id()));
    let now = Utc::now().timestamp();
    let mut session = bridge.session(&id).unwrap_or_else(|| Session {
        since: now,
        ..Session::default()
    });
    bridge.report(&Logged {
        repo: place.linked.path.clone(),
        session: id.clone(),
        source: source.to_owned(),
        feature: given("feature"),
        state,
        kind,
        did: given("did"),
        broken: given("broken"),
        next: given("next"),
        since: session.since,
        at: now,
        day: None,
    })?;
    session.since = now;
    // The report is safe. At worst the AI is asked for it once more.
    let _ = look_again(&mut session, &place);
    let _ = bridge.save_session(&id, &session);
    Ok(format!(
        "Saved to the history of “{}”.",
        place.linked.project
    ))
}

fn past_day(text: &str) -> Result<NaiveDate> {
    let day = NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_err(|_| AppError::InvalidInput("“day” has to look like 2026-01-31.".into()))?;
    // A day more, because the user's day can end after midnight.
    if day > Local::now().date_naive() + Days::new(1) {
        return Err(AppError::InvalidInput("“day” is in the future.".into()));
    }
    Ok(day)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    struct Setup {
        _dir: tempfile::TempDir,
        repo: PathBuf,
        bridge: Bridge,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = root.join("code").join("trail map");
        let git = Repository::init(&repo).unwrap();
        fs::write(repo.join("a.txt"), "one").unwrap();
        fs::write(repo.join(".gitignore"), "ignored.txt").unwrap();
        commit(&git);
        let bridge = Bridge::new(root.join("agent"));
        fs::create_dir_all(bridge.folder()).unwrap();
        let linked = [Linked {
            project: "Trail map".into(),
            path: repo.display().to_string(),
            features: vec!["Login (works)".into()],
        }];
        fs::write(
            bridge.folder().join("projects.json"),
            serde_json::to_string(&linked).unwrap(),
        )
        .unwrap();
        Setup {
            _dir: dir,
            repo,
            bridge,
        }
    }

    fn commit(git: &Repository) {
        let mut index = git.index().unwrap();
        index
            .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree = git.find_tree(index.write_tree().unwrap()).unwrap();
        let me = git2::Signature::now("Me", "me@example.com").unwrap();
        let parent = git.head().ok().and_then(|head| head.peel_to_commit().ok());
        let parents: Vec<_> = parent.iter().collect();
        git.commit(Some("HEAD"), &me, &me, "Work", &tree, &parents)
            .unwrap();
    }

    fn hook(cwd: &Path) -> Value {
        json!({"session_id": "s1", "cwd": cwd, "stop_hook_active": false})
    }

    fn ask(bridge: &Bridge, messages: &[Value]) -> Vec<Value> {
        let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
        let mut output = Vec::new();
        serve(bridge, input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn call(folder: &Path) -> Value {
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {
            "name": "log_work",
            "arguments": {"folder": folder, "feature": "Zoom", "state": "works",
                          "did": "It zooms.", "session": "s1"}
        }})
    }

    #[test]
    fn asks_once_for_each_change_and_not_for_a_commit() {
        let Setup { repo, bridge, .. } = &setup();
        let stop = || on_stop(bridge, &hook(repo)).unwrap();
        fs::write(repo.join("old.txt"), "from before the session").unwrap();
        let start = on_start(bridge, &hook(repo)).unwrap().unwrap();
        assert!(start.to_string().contains("Trail map"));
        assert!(stop().is_none(), "nothing changed yet");

        fs::write(repo.join("ignored.txt"), "x").unwrap();
        assert!(stop().is_none());
        fs::write(repo.join("a.txt"), "changed").unwrap();
        let mut again = hook(repo);
        again["stop_hook_active"] = true.into();
        assert!(on_stop(bridge, &again).unwrap().is_none());
        assert!(stop().unwrap().to_string().contains("log_work"));
        assert!(stop().is_none(), "asked already");

        commit(&Repository::open(repo).unwrap());
        assert!(stop().is_none(), "the same files, committed");
        fs::write(repo.join("new.txt"), "more").unwrap();
        assert!(stop().is_some());
    }

    #[test]
    fn a_report_also_answers_the_question() {
        let Setup { repo, bridge, .. } = &setup();
        on_start(bridge, &hook(repo)).unwrap();
        fs::write(repo.join("a.txt"), "changed").unwrap();
        let answers = ask(
            bridge,
            &[
                json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                    "protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-code"}}}),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
                call(&repo.join(".git")),
                call(repo),
                json!({"jsonrpc": "2.0", "id": 6, "method": "server/discover"}),
            ],
        );
        assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answers[1]["result"]["tools"][0]["name"], "log_work");
        let last = &answers[3]["result"];
        assert_eq!(last["isError"], false);
        assert_eq!(
            last["content"][0]["text"],
            "Saved to the history of “Trail map”."
        );
        assert_eq!(answers[4]["error"]["code"], -32601);
        assert!(on_stop(bridge, &hook(repo)).unwrap().is_none());

        let reports = bridge.folder().join("reports");
        let file = fs::read_dir(reports).unwrap().next().unwrap().unwrap();
        let logged: Logged = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        assert_eq!(logged.repo, repo.display().to_string());
        assert_eq!(
            (logged.source.as_str(), logged.session.as_str()),
            ("claude", "s1")
        );
        assert_eq!(logged.state, WorkState::Works);
    }

    #[test]
    fn finds_the_project_from_above_below_and_a_worktree() {
        let Setup { repo, bridge, .. } = &setup();
        let found = |folder: &Path| {
            let places = places(bridge.linked(), folder);
            places.into_iter().map(|p| p.folder).collect::<Vec<_>>()
        };
        fs::create_dir(repo.join("src")).unwrap();
        let code = repo.parent().unwrap();
        assert_eq!(found(&repo.join("src")), std::slice::from_ref(repo));
        assert_eq!(found(code), std::slice::from_ref(repo));

        let tree = code.parent().unwrap().join("tree");
        Repository::open(repo)
            .unwrap()
            .worktree("tree", &tree, None)
            .unwrap();
        assert_eq!(found(&tree), std::slice::from_ref(&tree));
        on_start(bridge, &hook(&tree)).unwrap().unwrap();
        fs::write(tree.join("a.txt"), "changed").unwrap();
        assert!(on_stop(bridge, &hook(&tree)).unwrap().is_some());

        let other = code.parent().unwrap().join("elsewhere");
        Repository::init(&other).unwrap();
        assert!(found(&other).is_empty());
        let offered = on_start(bridge, &hook(&other)).unwrap().unwrap();
        assert!(offered.to_string().contains("add_project"));
        assert!(on_stop(bridge, &hook(&other)).unwrap().is_none());
        let refused = &ask(bridge, &[call(&other)])[0]["result"];
        assert_eq!(refused["isError"], true);
    }

    fn add(folder: &Path, agreed: bool) -> Value {
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {
            "name": "add_project", "arguments": {"folder": folder, "agreed": agreed}
        }})
    }

    #[test]
    fn a_repo_is_added_only_if_the_user_wants_it() {
        let Setup { repo, bridge, .. } = &setup();
        let other = repo.parent().unwrap().join("elsewhere");
        Repository::init(&other).unwrap();
        fs::create_dir(other.join("src")).unwrap();
        let said = |message: Value| {
            let result = ask(bridge, &[message])[0]["result"].clone();
            let text = result["content"][0]["text"].as_str().unwrap().to_owned();
            (result["isError"] == false, text)
        };
        assert!(said(call(&other)).1.contains("add_project"));
        assert!(said(add(&other, false)).0);
        assert!(on_start(bridge, &hook(&other)).unwrap().is_none());
        assert!(said(call(&other)).1.contains("doesn't want"));

        assert!(said(add(&other.join("src"), true))
            .1
            .contains("“elsewhere”"));
        assert!(said(call(&other)).0, "it can be reported on right away");
        assert!(said(add(&other, true)).1.contains("already"));
        assert!(said(add(repo, true)).1.contains("already"));
        let nowhere = tempfile::tempdir().unwrap();
        assert!(!said(add(nowhere.path(), true)).0);
    }

    #[test]
    fn old_work_is_reported_with_its_day() {
        let Setup { repo, bridge, .. } = &setup();
        let on = |day: &str| {
            let mut message = call(repo);
            message["params"]["arguments"]["day"] = day.into();
            ask(bridge, &[message])[0]["result"]["isError"] == false
        };
        assert!(on("2026-01-05"));
        assert!(!on("yesterday"));
        assert!(!on("2999-01-01"));
        assert!(bridge.session("s1").is_none(), "this session did nothing");
        let file = fs::read_dir(bridge.folder().join("reports"))
            .unwrap()
            .next();
        let logged = fs::read(file.unwrap().unwrap().path()).unwrap();
        let logged: Logged = serde_json::from_slice(&logged).unwrap();
        assert_eq!(logged.day.unwrap().to_string(), "2026-01-05");
    }

    #[test]
    fn says_what_is_missing_and_survives_nonsense() {
        let Setup { repo, bridge, .. } = &setup();
        let mut vague = call(repo);
        vague["params"]["arguments"]["state"] = "great".into();
        let mut empty = call(repo);
        empty["params"]["arguments"] = Value::Null;
        for message in [vague, empty] {
            assert_eq!(ask(bridge, &[message])[0]["result"]["isError"], true);
        }
        let mut output = Vec::new();
        serve(bridge, "nonsense\n\n[1]\n".as_bytes(), &mut output).unwrap();
        assert!(String::from_utf8(output).unwrap().contains("-32700"));
        assert!(!bridge.folder().join("reports").exists());
    }
}
