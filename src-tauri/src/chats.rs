//! Reads the files in which Claude Code keeps its sessions, to show what the
//! user asked for and which files were changed. Only what belongs to a linked
//! repo is stored, nothing leaves the computer, and the files aren't changed.
//!
//! A session is often started in another folder than the repo, so it counts for
//! a project from the moment it works in that project's repo.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use memchr::memmem;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use ts_rs::TS;

use crate::cards::clip;
use crate::days::Calendar;
use crate::db::Db;
use crate::error::Result;
use crate::settings::Settings;
use crate::{config, connect, scanner};

/// Something the user asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Request {
    #[ts(type = "number")]
    pub at: i64,
    pub text: String,
}

pub fn start(app: &AppHandle) -> Result<()> {
    let app = app.clone();
    std::thread::Builder::new()
        .name("chats".into())
        .spawn(move || {
            let db = app.state::<Db>();
            loop {
                let read = connect::claude_folder()
                    .and_then(|claude| scan(&db, &claude.join("projects"), Local));
                match read {
                    Ok(true) => {
                        if let Err(error) = scanner::recount(&app) {
                            eprintln!("Counting the time failed: {error}");
                        }
                    }
                    Ok(false) => {}
                    Err(error) => eprintln!("Reading Claude Code's sessions failed: {error}"),
                }
                std::thread::sleep(config::CHATS_INTERVAL);
            }
        })?;
    Ok(())
}

/// What the result of reading a file depends on, besides the file.
struct Basis<Tz> {
    calendar: Calendar<Tz>,
    /// The longest path first, so a repo inside another one wins.
    repos: Vec<Repo>,
    key: String,
}

struct Repo {
    project: i64,
    path: String,
}

impl<Tz> Basis<Tz> {
    fn load(connection: &Connection, zone: Tz) -> Result<Option<Self>> {
        let settings = Settings::load(connection)?;
        if !settings.read_chats {
            return Ok(None);
        }
        let mut repos = connection
            .prepare_cached("SELECT project_id, path FROM repos ORDER BY path")?
            .query_map([], |row| {
                Ok(Repo {
                    project: row.get(0)?,
                    path: plain(&row.get::<_, String>(1)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if repos.is_empty() {
            return Ok(None);
        }
        repos.sort_by_key(|repo| std::cmp::Reverse(repo.path.len()));
        let mut hasher = DefaultHasher::new();
        settings.day_cutoff_hour.hash(&mut hasher);
        for repo in &repos {
            (repo.project, &repo.path).hash(&mut hasher);
        }
        Ok(Some(Self {
            calendar: Calendar {
                zone,
                cutoff_hour: settings.day_cutoff_hour,
            },
            repos,
            key: format!("{:x}", hasher.finish()),
        }))
    }

    /// The project, and the rest of the path inside its repo.
    fn find<'a>(&self, path: &'a str) -> Option<(i64, &'a str)> {
        let plain = plain(path);
        self.repos.iter().find_map(|repo| {
            let rest = plain.strip_prefix(&repo.path)?;
            if !rest.is_empty() && !rest.starts_with('/') {
                return None;
            }
            // Changing the case can change the length, but not in normal paths.
            let start = path.len().checked_sub(rest.len())?;
            let rest = path.get(start..)?;
            Some((repo.project, rest.trim_start_matches(['/', '\\'])))
        })
    }

    /// The repo that a command moves to with `cd`.
    fn entered(&self, command: &str) -> Option<i64> {
        let command = plain(command);
        self.repos.iter().find_map(|repo| {
            [repo.path.clone(), unix_path(&repo.path)]
                .iter()
                .filter(|form| !form.is_empty())
                .flat_map(|form| {
                    command
                        .match_indices(form.as_str())
                        .map(move |m| (form, m.0))
                })
                .any(|(form, at)| {
                    let before = command[..at].trim_end_matches(['"', '\'']);
                    let after = command[at + form.len()..].chars().next();
                    ["cd ", "set-location ", "git -c "]
                        .iter()
                        .any(|cd| before.ends_with(cd))
                        && after.is_none_or(|c| !c.is_alphanumeric() && !"-_.".contains(c))
                })
                .then_some(repo.project)
        })
    }
}

/// So that two ways to write a path compare as equal.
fn plain(path: &str) -> String {
    let path = path.replace("\\\\", "/").replace('\\', "/");
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    }
}

/// `c:/x` as Git Bash writes it, or nothing.
fn unix_path(path: &str) -> String {
    match path.split_once(":/") {
        Some((drive, rest)) if drive.len() == 1 => format!("/{drive}/{rest}"),
        _ => String::new(),
    }
}

/// Reads what is new. Returns whether there is something new to show.
pub fn scan<Tz: TimeZone>(db: &Db, folder: &Path, zone: Tz) -> Result<bool> {
    let Some(basis) = db.with(|connection| Basis::load(connection, zone))? else {
        return Ok(false);
    };
    let known = db.with(|connection| known_files(connection))?;
    let mut changed = false;
    for path in files(folder) {
        let Ok(size) = path.metadata().map(|data| data.len()) else {
            continue;
        };
        let name = path.display().to_string();
        let before = known
            .get(&name)
            .filter(|known| known.basis == basis.key && known.size <= size);
        if before.is_some_and(|known| known.size == size) {
            continue;
        }
        // One damaged file must not keep the others out.
        match read(&path, before, &basis) {
            Ok(mut chat) => {
                chat.file.size = size;
                changed |=
                    db.with(|connection| save(connection, &name, before.is_none(), &chat))?;
            }
            Err(error) => eprintln!("{name} can't be read: {error}"),
        }
    }
    Ok(changed)
}

/// The sessions, without the ones of helpers that Claude starts itself.
fn files(folder: &Path) -> Vec<PathBuf> {
    let inside = |folder: &Path| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<_>>()
    };
    inside(folder)
        .iter()
        .flat_map(|project| inside(project))
        .filter(|path| path.extension() == Some(OsStr::new("jsonl")))
        .collect()
}

#[derive(Debug, Clone, Default)]
struct KnownFile {
    size: u64,
    /// The start of the last request: more can have followed on it.
    read_to: u64,
    basis: String,
    title: String,
    folder: String,
    /// It fills in the history, so its time isn't work.
    fills_in: bool,
}

fn known_files(connection: &Connection) -> Result<HashMap<String, KnownFile>> {
    Ok(connection
        .prepare_cached(
            "SELECT path, size, read_to, basis, title, folder, fills_in FROM chat_files",
        )?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                KnownFile {
                    size: row.get(1)?,
                    read_to: row.get(2)?,
                    basis: row.get(3)?,
                    title: row.get(4)?,
                    folder: row.get(5)?,
                    fills_in: row.get(6)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug)]
struct Chat {
    session: String,
    file: KnownFile,
    parts: BTreeMap<(i64, NaiveDate), Part>,
}

/// What a session did for one project on one day.
#[derive(Debug)]
struct Part {
    asked: Vec<Request>,
    files: BTreeSet<String>,
    start: i64,
    end: i64,
    /// When something happened, without the long pauses.
    active: Vec<Span>,
}

type Span = (i64, i64);

/// Sorts them, and joins the ones without a long pause in between.
fn joined(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_unstable();
    let mut joined: Vec<Span> = Vec::new();
    for (start, end) in spans {
        match joined.last_mut() {
            Some(last) if start - last.1 <= config::CHAT_PAUSE_SECONDS => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

impl Part {
    fn new(at: i64) -> Self {
        Self {
            asked: Vec::new(),
            files: BTreeSet::new(),
            start: at,
            end: at,
            active: Vec::new(),
        }
    }

    fn work(&mut self, at: i64) {
        match self.active.last_mut() {
            Some(last) if (0..=config::CHAT_PAUSE_SECONDS).contains(&(at - last.1)) => last.1 = at,
            _ => self.active.push((at, at)),
        }
    }

    fn ask(&mut self, request: &Request) {
        if self.asked.len() < config::CHAT_REQUESTS && !self.asked.contains(request) {
            self.asked.push(request.clone());
        }
    }
}

/// The parts of a line that every message has.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Head {
    #[serde(rename = "type")]
    kind: String,
    cwd: Option<String>,
    timestamp: Option<DateTime<chrono::Utc>>,
    entrypoint: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
}

/// Calls `see` with every complete line and where it begins.
fn lines(path: &Path, from: u64, mut see: impl FnMut(&[u8], u64)) -> Result<()> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut file = BufReader::with_capacity(1 << 20, file);
    let mut line = Vec::new();
    let mut at = from;
    loop {
        line.clear();
        let length = file.read_until(b'\n', &mut line)?;
        // The last one may still be being written.
        if line.last() != Some(&b'\n') {
            return Ok(());
        }
        see(&line, at);
        at += length as u64;
    }
}

fn read<Tz: TimeZone>(path: &Path, before: Option<&KnownFile>, basis: &Basis<Tz>) -> Result<Chat> {
    let name = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let project = name(path.parent().and_then(Path::file_name));
    let mut file = before.cloned().unwrap_or_default();
    file.basis.clone_from(&basis.key);
    let mut parts: BTreeMap<(i64, NaiveDate), Part> = BTreeMap::new();
    let mut turn: Option<Request> = None;
    // Most lines are in the same folder as the one before.
    let mut here: (String, Option<i64>) = (String::new(), None);
    let find = [
        &br#""type":"user""#[..],
        br#""type":"assistant""#,
        br#"-title""#,
    ]
    .map(memmem::Finder::new);
    let uses_tool = memmem::Finder::new(br#""type":"tool_use""#);
    let tool_result = memmem::Finder::new(br#""tool_use_id""#);

    lines(path, file.read_to, |line, at| {
        if find.iter().all(|kind| kind.find(line).is_none()) {
            return;
        }
        let Ok(head) = serde_json::from_slice::<Head>(line) else {
            return;
        };
        if head.kind.ends_with("-title") {
            if let Ok(line) = serde_json::from_slice::<Value>(line) {
                match (line["customTitle"].as_str(), line["aiTitle"].as_str()) {
                    (Some(title), _) => file.title = title.to_owned(),
                    (None, Some(title)) if file.title.is_empty() => file.title = title.to_owned(),
                    _ => {}
                }
            }
            return;
        }
        // Programs also use Claude Code, and nobody asked for those sessions.
        let by_program = head.entrypoint.is_some_and(|by| by.starts_with("sdk"));
        let (Some(time), false) = (head.timestamp, by_program || head.is_sidechain) else {
            return;
        };
        let time = time.timestamp();
        if let Some(cwd) = head.cwd.filter(|cwd| *cwd != here.0) {
            // The session is kept under the name of the folder it started in.
            let is_start = file_name_for(&cwd) == project && file_name_for(&file.folder) != project;
            if file.folder.is_empty() || is_start {
                file.folder.clone_from(&cwd);
            }
            here = (cwd.clone(), basis.find(&cwd).map(|(project, _)| project));
        }

        let mut worked: Vec<(i64, Option<String>)> = Vec::new();
        if head.kind == "user" {
            let by_user =
                !head.is_meta && !head.is_compact_summary && tool_result.find(line).is_none();
            if by_user {
                let asked = serde_json::from_slice::<Value>(line).ok();
                if let Some(text) = asked.and_then(|line| request(&line["message"]["content"])) {
                    file.read_to = at;
                    file.fills_in |= fills_in(&text);
                    turn = Some(Request {
                        at: time,
                        text: clip(&text, config::CHAT_REQUEST_LENGTH),
                    });
                }
            }
        } else if uses_tool.find(line).is_some() {
            if let Ok(line) = serde_json::from_slice::<Value>(line) {
                worked = tools(&line["message"]["content"], basis);
            }
        }
        worked.extend(here.1.map(|project| (project, None)));
        for (project, changed) in worked {
            let day = basis.calendar.day_of(time);
            let asked = turn.as_ref().map(|turn| turn.at);
            let asked = asked.filter(|at| basis.calendar.day_of(*at) == day);
            let part = parts
                .entry((project, day))
                .or_insert_with(|| Part::new(asked.unwrap_or(time)));
            part.end = part.end.max(time);
            // The work begins with the request, not with the first change.
            if let Some(asked) = asked.filter(|at| part.active.last().is_none_or(|l| l.1 < *at)) {
                part.work(asked);
            }
            part.work(time);
            if let Some(turn) = &turn {
                part.ask(turn);
            }
            if let Some(changed) = changed.filter(|_| part.files.len() < config::CHAT_FILES) {
                part.files.insert(changed);
            }
        }
    })?;
    if file.fills_in {
        parts.clear();
    }
    Ok(Chat {
        session: name(path.file_stem()),
        file,
        parts,
    })
}

/// Whether the user asked for what "Find my projects" or "Fill in from the
/// beginning" opens.
fn fills_in(request: &str) -> bool {
    let request = plain(request);
    request.contains("do what it says: ")
        && request.contains(&format!("/{}/", config::CATCH_UP_FOLDER))
}

/// How Claude Code names the folder with the sessions of a folder.
fn file_name_for(folder: &str) -> String {
    let safe = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    folder.chars().map(safe).collect()
}

/// Which projects the tools in a message work on, and the files they change.
fn tools<Tz>(content: &Value, basis: &Basis<Tz>) -> Vec<(i64, Option<String>)> {
    let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
    let uses = blocks.iter().filter(|block| block["type"] == "tool_use");
    uses.filter_map(|block| {
        let input = &block["input"];
        match block["name"].as_str()? {
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
                let path = input["file_path"].as_str();
                let path = path.or_else(|| input["notebook_path"].as_str())?;
                let (project, file) = basis.find(path)?;
                Some((project, Some(file.replace('\\', "/"))))
            }
            "Bash" | "PowerShell" => Some((basis.entered(input["command"].as_str()?)?, None)),
            _ => None,
        }
    })
    .collect()
}

/// The user's own words in a message, if there are any.
fn request(content: &Value) -> Option<String> {
    let mut text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => {
            let texts = blocks.iter().filter_map(|block| block["text"].as_str());
            texts.collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    // What the program adds to them.
    while let (Some(start), Some(end)) = (
        text.find("<system-reminder>"),
        text.find("</system-reminder>"),
    ) {
        if end < start {
            break;
        }
        text.replace_range(start..end + "</system-reminder>".len(), "");
    }
    while let Some(start) = ["<pasted_content", "</pasted_content"]
        .iter()
        .find_map(|tag| text.find(tag))
    {
        let end = text[start..].find('>')?;
        text.replace_range(start..=start + end, "");
    }
    let text = text.trim();
    // Commands, their output, and messages from programs.
    let tag = text
        .strip_prefix('<')
        .and_then(|rest| rest.split('>').next());
    let from_program = tag.is_some_and(|tag| tag.contains('-') && !tag.contains(' '))
        || text.starts_with("[Request interrupted")
        || text.starts_with("Caveat: The messages below");
    (!text.is_empty() && !from_program).then(|| text.to_owned())
}

/// `again`: the whole file was read, and replaces what was stored from it.
fn save(connection: &mut Connection, path: &str, again: bool, chat: &Chat) -> Result<bool> {
    let transaction = connection.transaction()?;
    let mut changed = 0;
    if again {
        changed += transaction.execute(
            "DELETE FROM chats WHERE session = ?1 AND NOT hidden",
            [&chat.session],
        )?;
    }
    for ((project, day), part) in &chat.parts {
        let day = day.to_string();
        let mut asked = Vec::new();
        let mut files = BTreeSet::new();
        let mut active = part.active.clone();
        let before: Option<(String, String, String)> = transaction
            .query_row(
                "SELECT asked, files, active FROM chats
                 WHERE project_id = ?1 AND session = ?2 AND day = ?3 AND NOT hidden",
                (project, &chat.session, &day),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some(before) = before {
            asked = serde_json::from_str(&before.0)?;
            files = serde_json::from_str(&before.1)?;
            active.extend(serde_json::from_str::<Vec<Span>>(&before.2)?);
        }
        let mut whole = Part {
            asked,
            files,
            start: part.start,
            end: part.end,
            active: joined(active),
        };
        part.asked.iter().for_each(|request| whole.ask(request));
        whole.files.extend(part.files.iter().cloned());
        changed += transaction.execute(
            "INSERT INTO chats (project_id, session, day, asked, files, started_at, ended_at,
                                active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (project_id, session, day) DO UPDATE SET
                 asked = excluded.asked, files = excluded.files,
                 started_at = min(started_at, excluded.started_at),
                 ended_at = max(ended_at, excluded.ended_at),
                 active = excluded.active
             WHERE NOT hidden AND (asked <> excluded.asked OR files <> excluded.files
                                   OR ended_at < excluded.ended_at
                                   OR active <> excluded.active)",
            (
                project,
                &chat.session,
                &day,
                serde_json::to_string(&whole.asked)?,
                serde_json::to_string(&whole.files)?,
                whole.start,
                whole.end,
                serde_json::to_string(&whole.active)?,
            ),
        )?;
    }
    let file = &chat.file;
    changed += transaction.execute(
        "UPDATE chats SET title = ?2, folder = ?3
         WHERE session = ?1 AND NOT hidden AND (title <> ?2 OR folder <> ?3)",
        (&chat.session, &file.title, &file.folder),
    )?;
    transaction.execute(
        "INSERT OR REPLACE INTO chat_files (path, size, read_to, basis, title, folder, fills_in)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            path,
            file.size,
            file.read_to,
            &file.basis,
            &file.title,
            &file.folder,
            file.fills_in,
        ),
    )?;
    transaction.commit()?;
    Ok(changed > 0)
}

/// A stored chat, for continuing or summarizing it.
#[derive(Debug)]
pub struct Stored {
    pub project: i64,
    pub session: String,
    pub title: String,
    pub folder: String,
    pub asked: Vec<Request>,
    pub files: Vec<String>,
    pub started_at: i64,
    pub ended_at: i64,
}

pub fn find(connection: &Connection, id: i64) -> Result<Option<Stored>> {
    let found = connection
        .query_row(
            "SELECT project_id, session, title, folder, started_at, ended_at, asked, files
             FROM chats WHERE id = ?1",
            [id],
            |row| {
                let chat = Stored {
                    project: row.get(0)?,
                    session: row.get(1)?,
                    title: row.get(2)?,
                    folder: row.get(3)?,
                    started_at: row.get(4)?,
                    ended_at: row.get(5)?,
                    asked: Vec::new(),
                    files: Vec::new(),
                };
                Ok((chat, row.get::<_, String>(6)?, row.get::<_, String>(7)?))
            },
        )
        .optional()?;
    let Some((mut chat, asked, files)) = found else {
        return Ok(None);
    };
    chat.asked = serde_json::from_str(&asked)?;
    chat.files = serde_json::from_str(&files)?;
    Ok(Some(chat))
}

/// Hides a chat for good, and forgets what it said and how long it took.
pub fn forget(connection: &Connection, id: i64) -> Result<()> {
    connection.execute(
        "UPDATE chats SET hidden = 1, title = '', asked = '[]', files = '[]', active = '[]'
         WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// Each request of the chat with Claude's last answer to it. `None` if Claude
/// Code has deleted the file, which it does after a while.
pub fn conversation(claude: &Path, chat: &Stored, limit: usize) -> Result<Option<String>> {
    Ok(conversations(claude, &[chat], limit)?.remove(&0))
}

/// The same for several chats, by their place in `chats`. A file that holds more
/// than one of them is read only once. Over `limit` characters, the beginning of
/// a chat is left out.
pub fn conversations(
    claude: &Path,
    chats: &[&Stored],
    limit: usize,
) -> Result<HashMap<usize, String>> {
    // By session, and then by the time of each request.
    let mut wanted: HashMap<&str, HashMap<i64, usize>> = HashMap::new();
    for (place, chat) in chats.iter().enumerate() {
        let times = wanted.entry(&chat.session).or_default();
        times.extend(chat.asked.iter().map(|asked| (asked.at, place)));
    }
    let mut all = HashMap::new();
    for file in files(&claude.join("projects")) {
        let Some(session) = file.file_stem().and_then(OsStr::to_str) else {
            continue;
        };
        let Some(times) = wanted.get(session) else {
            continue;
        };
        let mut turns = turns(&file, times)?;
        for (place, _) in (0..).zip(chats).filter(|(_, chat)| chat.session == session) {
            let turns = turns.remove(&place).unwrap_or_default();
            all.insert(place, shortened(&turns, limit));
        }
    }
    Ok(all)
}

type Turns = Vec<(String, String)>;

/// `times` says which chat the request at that moment belongs to.
fn turns(file: &Path, times: &HashMap<i64, usize>) -> Result<HashMap<usize, Turns>> {
    let mut all: HashMap<usize, Turns> = HashMap::new();
    let mut current = None;
    let find = [&br#""type":"user""#[..], br#""type":"assistant""#].map(memmem::Finder::new);
    let tool_result = memmem::Finder::new(br#""tool_use_id""#);
    lines(file, 0, |line, _| {
        // Most of a file is what tools returned.
        if find.iter().all(|kind| kind.find(line).is_none()) || tool_result.find(line).is_some() {
            return;
        }
        let Ok(head) = serde_json::from_slice::<Head>(line) else {
            return;
        };
        let spoken = matches!(head.kind.as_str(), "user" | "assistant");
        if !spoken || head.is_meta || head.is_sidechain || head.is_compact_summary {
            return;
        }
        let Ok(line) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let Some(text) = request(&line["message"]["content"]) else {
            return;
        };
        let text = clip(&text, config::CHAT_SUMMARY_TURN_LENGTH);
        if head.kind == "user" {
            let at = head.timestamp.map(|time| time.timestamp());
            current = at.and_then(|at| times.get(&at)).copied();
            if let Some(place) = current {
                all.entry(place).or_default().push((text, String::new()));
            }
        } else if let Some(turn) = current
            .and_then(|place| all.get_mut(&place))
            .and_then(|turns| turns.last_mut())
        {
            turn.1 = text;
        }
    })?;
    Ok(all)
}

/// The end tells best how things turned out.
fn shortened(turns: &Turns, limit: usize) -> String {
    let mut length = 0;
    let mut kept: Vec<String> = Vec::new();
    for (asked, answer) in turns.iter().rev() {
        let turn = format!("USER:\n{asked}\n\nCLAUDE:\n{answer}\n");
        length += turn.len();
        if length > limit {
            break;
        }
        kept.push(turn);
    }
    kept.reverse();
    kept.join("\n")
}

/// Every folder in which a session wrote a file.
pub fn edited_folders(claude: &Path) -> BTreeSet<PathBuf> {
    let uses_tool = memmem::Finder::new(br#""type":"tool_use""#);
    let has_path = memmem::Finder::new(br#""file_path""#);
    let mut folders = BTreeSet::new();
    for file in files(&claude.join("projects")) {
        let read = lines(&file, 0, |line, _| {
            if uses_tool.find(line).is_none() || has_path.find(line).is_none() {
                return;
            }
            let Ok(line) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            let content = line["message"]["content"].as_array();
            for block in content.into_iter().flatten() {
                let writes = matches!(block["name"].as_str(), Some("Write" | "Edit" | "MultiEdit"));
                let path = block["input"]["file_path"].as_str().map(Path::new);
                let path = path.filter(|path| writes && path.is_absolute());
                if let Some(folder) = path.and_then(Path::parent) {
                    folders.insert(folder.to_owned());
                }
            }
        });
        if let Err(error) = read {
            eprintln!("{} can't be read: {error}", file.display());
        }
    }
    folders
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use chrono_tz::Europe::Rome;
    use serde_json::json;
    use std::io::Write;

    const REPO: &str = if cfg!(windows) {
        "C:\\Code\\App"
    } else {
        "/Code/App"
    };
    const HOME: &str = if cfg!(windows) { "C:\\" } else { "/" };

    struct Home {
        dir: tempfile::TempDir,
        db: Db,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("projects").join(file_name_for(HOME))).unwrap();
            let db = Db::open(&dir.path().join("logbook.db"));
            db.with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at)
                     VALUES (1, 'App', '', 0), (2, 'Other', '', 0);",
                )?;
                c.execute(
                    "INSERT INTO repos (id, project_id, path) VALUES (1, 1, ?1)",
                    [REPO],
                )?;
                Ok(())
            })
            .unwrap();
            Self { dir, db }
        }

        fn write(&self, session: &str, lines: &[Value]) {
            let folder = self.dir.path().join("projects").join(file_name_for(HOME));
            let path = folder.join(format!("{session}.jsonl"));
            let mut file = File::options()
                .create(true)
                .append(true)
                .open(path)
                .unwrap();
            for line in lines {
                writeln!(file, "{line}").unwrap();
            }
        }

        fn scan(&self) -> bool {
            scan(&self.db, &self.dir.path().join("projects"), Rome).unwrap()
        }

        fn chats(&self) -> Vec<(String, Stored)> {
            self.db
                .with(|c| {
                    let ids: Vec<(String, i64)> = c
                        .prepare("SELECT day, id FROM chats WHERE NOT hidden ORDER BY day, id")?
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?;
                    let chat = |(day, id): (String, i64)| (day, find(c, id).unwrap().unwrap());
                    Ok(ids.into_iter().map(chat).collect())
                })
                .unwrap()
        }
    }

    impl Home {
        /// In minutes since 10:00 on the 5th.
        fn active(&self) -> Vec<[i64; 2]> {
            let ten = "2026-01-05T10:00:00Z".parse::<DateTime<chrono::Utc>>();
            let ten = ten.unwrap().timestamp();
            let sql = "SELECT active FROM chats ORDER BY day, id";
            let all = self
                .db
                .with(|c| {
                    let mut statement = c.prepare(sql)?;
                    let rows = statement.query_map([], |row| row.get(0))?;
                    Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
                })
                .unwrap();
            all.iter()
                .flat_map(|spans| serde_json::from_str::<Vec<[i64; 2]>>(spans).unwrap())
                .map(|span| span.map(|at| (at - ten) / 60))
                .collect()
        }
    }

    fn line(kind: &str, time: &str, cwd: &str, content: Value) -> Value {
        json!({"type": kind, "timestamp": format!("2026-01-{time}:00.000Z"), "cwd": cwd,
               "entrypoint": "cli", "message": {"role": kind, "content": content}})
    }

    fn user(time: &str, text: &str) -> Value {
        line("user", time, HOME, json!(text))
    }

    fn tool(time: &str, name: &str, input: Value) -> Value {
        let content = json!([{"type": "tool_use", "name": name, "input": input}]);
        line("assistant", time, HOME, content)
    }

    fn edit(time: &str, file: &str) -> Value {
        let path = Path::new(REPO).join(file).display().to_string();
        tool(time, "Edit", json!({"file_path": path}))
    }

    #[test]
    fn a_session_counts_where_it_works() {
        let home = Home::new();
        home.write(
            "s1",
            &[
                json!({"type": "custom-title", "customTitle": "Dark mode", "sessionId": "s1"}),
                user("05T09:00", "what is the weather"),
                user(
                    "05T10:00",
                    "<system-reminder>x</system-reminder>make it <b>dark</b>",
                ),
                edit("05T10:05", "src/a.css"),
                edit("05T10:06", "src/a.css"),
                user("05T10:07", "<command-name>/clear</command-name>"),
                // Another day, and another way to get there.
                user("06T10:00", "run the tests"),
                tool(
                    "06T10:01",
                    "Bash",
                    json!({"command": format!("cd \"{REPO}\"; npm test")}),
                ),
                user("07T10:00", "not about the app"),
                tool(
                    "07T10:01",
                    "Bash",
                    json!({"command": format!("cd \"{REPO}2\"; ls {REPO}")}),
                ),
            ],
        );
        home.write("empty", &[user("05T09:00", "hello")]);
        assert!(home.scan());
        assert!(!home.scan(), "nothing is new");

        let chats = home.chats();
        assert_eq!(chats.len(), 2, "{chats:?}");
        let (day, first) = &chats[0];
        assert_eq!(
            (day.as_str(), first.title.as_str()),
            ("2026-01-05", "Dark mode")
        );
        assert_eq!(first.folder, HOME);
        assert_eq!(first.asked.len(), 1);
        assert_eq!(first.asked[0].text, "make it <b>dark</b>");
        assert_eq!(first.files, ["src/a.css"]);
        assert_eq!(first.ended_at - first.started_at, 6 * 60);
        assert_eq!(chats[1].1.asked[0].text, "run the tests");
    }

    #[test]
    fn only_what_is_new_is_added() {
        let home = Home::new();
        home.write("s1", &[user("05T10:00", "first"), edit("05T10:05", "a")]);
        assert!(home.scan());
        home.write("s1", &[edit("05T10:10", "b")]);
        assert!(home.scan());
        home.write("s1", &[user("05T11:00", "second"), edit("05T11:05", "a")]);
        assert!(home.scan());
        let chats = home.chats();
        assert_eq!(chats.len(), 1);
        let texts: Vec<&str> = chats[0].1.asked.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(texts, ["first", "second"]);
        assert_eq!(chats[0].1.files, ["a", "b"]);
        assert_eq!(chats[0].1.ended_at - chats[0].1.started_at, 65 * 60);
        // The pause before the second request isn't work.
        assert_eq!(home.active(), [[0, 10], [60, 65]]);
        home.write("s1", &[edit("05T11:20", "a"), edit("05T11:36", "a")]);
        assert!(home.scan());
        assert_eq!(home.active(), [[0, 10], [60, 80], [96, 96]]);
    }

    #[test]
    fn linking_a_repo_brings_its_old_sessions() {
        let home = Home::new();
        home.write("s1", &[user("05T10:00", "hi"), edit("05T10:05", "a")]);
        let link = |project: Option<i64>| {
            home.db
                .with(|c| {
                    c.execute("DELETE FROM repos", [])?;
                    if let Some(project) = project {
                        c.execute(
                            "INSERT INTO repos (project_id, path) VALUES (?1, ?2)",
                            (project, REPO),
                        )?;
                    }
                    Ok(())
                })
                .unwrap();
        };
        link(None);
        assert!(!home.scan());
        link(Some(2));
        assert!(home.scan());
        assert_eq!(home.chats()[0].1.project, 2);
        link(Some(1));
        assert!(home.scan());
        let chats = home.chats();
        assert_eq!((chats.len(), chats[0].1.project), (1, 1));
    }

    #[test]
    fn a_deleted_one_stays_away() {
        let home = Home::new();
        home.write("s1", &[user("05T10:00", "secret"), edit("05T10:05", "a")]);
        home.scan();
        home.db.with(|c| forget(c, 1)).unwrap();
        home.write("s1", &[edit("05T10:10", "b")]);
        home.scan();
        home.db
            .with(|c| Ok(c.execute("DELETE FROM chat_files", [])?))
            .unwrap();
        home.scan();
        assert!(home.chats().is_empty());
        let asked: String = home
            .db
            .with(|c| Ok(c.query_row("SELECT asked FROM chats", [], |row| row.get(0))?))
            .unwrap();
        assert_eq!(asked, "[]");
        assert!(home.active().is_empty());
    }

    #[test]
    fn filling_in_the_history_is_not_work() {
        let home = Home::new();
        let request = r"Fill in the history. Read this file first and do what it says: C:\a\.logbook\catch-up\1\start-here.md";
        home.write("s1", &[user("05T10:00", request), edit("05T10:05", "a")]);
        home.scan();
        home.write(
            "s1",
            &[user("05T11:00", "this one too"), edit("05T11:05", "a")],
        );
        home.scan();
        assert!(home.chats().is_empty());
    }

    #[test]
    fn programs_and_helpers_are_left_out() {
        let home = Home::new();
        let with = |mut line: Value, key: &str, value: Value| {
            line[key] = value;
            line
        };
        home.write(
            "s1",
            &[with(edit("05T10:05", "a"), "entrypoint", json!("sdk-cli"))],
        );
        home.write(
            "s2",
            &[with(edit("05T10:05", "a"), "isSidechain", json!(true))],
        );
        home.scan();
        assert!(home.chats().is_empty());
    }

    #[test]
    fn the_conversation_only_has_the_parts_about_the_project() {
        let home = Home::new();
        let said = |time: &str, text: &str| {
            line(
                "assistant",
                time,
                HOME,
                json!([{"type": "text", "text": text}]),
            )
        };
        home.write(
            "s1",
            &[
                user("05T09:00", "weather?"),
                said("05T09:01", "sunny"),
                user("05T10:00", "make it dark"),
                said("05T10:01", "starting"),
                edit("05T10:05", "a"),
                said("05T10:06", "it is dark"),
            ],
        );
        home.scan();
        let chat = &home.chats()[0].1;
        let text = conversation(home.dir.path(), chat, 1_000).unwrap().unwrap();
        assert_eq!(text, "USER:\nmake it dark\n\nCLAUDE:\nit is dark\n");
        let gone = home.dir.path().join("elsewhere");
        assert!(conversation(&gone, chat, 1_000).unwrap().is_none());
    }
}
