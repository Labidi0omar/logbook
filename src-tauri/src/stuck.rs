//! "I'm stuck": gathers what is known about the project and hands it, with the
//! user's question, to their own coding agent. Logbook doesn't look for the bug.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::Local;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use ts_rs::TS;

use crate::ai::{cli, prompt, ProviderId};
use crate::cards::{self, clip, Card};
use crate::changes::{self, Changes};
use crate::db::Db;
use crate::error::{AppError, Result};
use crate::settings::Settings;
use crate::{config, terminal};

/// What Logbook adds to the question.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Situation {
    /// The repo it is about.
    pub repo_id: Option<i32>,
    /// Markdown.
    pub context: String,
    /// Why the uncommitted changes are missing.
    pub problem: Option<String>,
    /// The agents it can be opened in, the preferred one first.
    pub agents: Vec<ProviderId>,
    /// Why there are none.
    pub no_agents: Option<String>,
}

struct Known {
    name: String,
    repo: Option<(i32, PathBuf)>,
    card: Option<Card>,
    /// Newest first.
    commits: Vec<String>,
    settings: Settings,
}

/// Without a `repo_id` it is about the repo with the latest commit.
fn known(connection: &Connection, project_id: i64, repo_id: Option<i64>) -> Result<Known> {
    let name = connection
        .query_row(
            "SELECT name FROM projects WHERE id = ?1",
            [project_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::InvalidInput("That project doesn't exist anymore.".into()))?;
    let repo = connection
        .query_row(
            "SELECT repos.id, path FROM repos LEFT JOIN commits ON repo_id = repos.id
             WHERE project_id = ?1 AND (?2 IS NULL OR repos.id = ?2)
             GROUP BY repos.id ORDER BY max(ts) DESC LIMIT 1",
            (project_id, repo_id),
            |row| Ok((row.get(0)?, PathBuf::from(row.get::<_, String>(1)?))),
        )
        .optional()?;
    let commits = connection
        .prepare(
            "SELECT message FROM commits WHERE repo_id = ?1 AND NOT is_ignored
             ORDER BY ts DESC LIMIT ?2",
        )?
        .query_map(
            (repo.as_ref().map(|(id, _)| *id), config::STUCK_COMMITS),
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Known {
        name,
        repo,
        card: cards::of_project(connection, project_id, 1)?.pop(),
        commits,
        settings: Settings::load(connection)?,
    })
}

impl Known {
    fn context(&self, changes: Option<&Changes>) -> String {
        let mut text = format!("## Where I am\n\nProject: {}\n", self.name);
        if let Some(card) = &self.card {
            for (label, line) in [
                ("I was doing", &card.text.doing),
                ("Broken", &card.text.broken),
                ("Next", &card.text.next),
                ("My note", &card.note),
            ] {
                if !line.is_empty() {
                    text.push_str(&format!("{label}: {line}\n"));
                }
            }
        }
        if !self.commits.is_empty() {
            text.push_str("\n## My last commits, newest first\n\n");
            for message in &self.commits {
                let message = clip(message.trim(), config::STUCK_COMMIT_LENGTH);
                let mut start = "- ";
                for line in message.lines().filter(|line| !line.trim().is_empty()) {
                    text.push_str(&format!("{start}{line}\n"));
                    start = "  ";
                }
            }
        }
        if let Some(changes) = changes {
            prompt::section(&mut text, "Changed but not committed yet", changes, false);
        }
        text
    }
}

pub fn situation(db: &Db, project_id: i64, repo_id: Option<i64>) -> Result<Situation> {
    let known = db.with(|connection| known(connection, project_id, repo_id))?;
    let (context, problem) = read(&known);
    let mut agents = Vec::new();
    let mut no_agents = None;
    if !terminal::SUPPORTED {
        no_agents = Some("Opening an agent only works on Windows so far.");
    } else if known.repo.is_none() {
        no_agents = Some("Link a repo to this project to open it in an agent.");
    } else {
        // The order from Settings, then whichever else is installed.
        let order = known.settings.ai_choice.order();
        for &id in order.iter().chain(&ProviderId::ALL) {
            if !agents.contains(&id) && cli::installed(id).is_some() {
                agents.push(id);
            }
        }
        if agents.is_empty() {
            no_agents = Some("Install Claude Code or Codex to open it there directly.");
        }
    }
    Ok(Situation {
        repo_id: known.repo.map(|(id, _)| id),
        context,
        problem,
        agents,
        no_agents: no_agents.map(str::to_owned),
    })
}

/// The context, and why a part of it is missing. Reads the repo, so don't hold
/// the database meanwhile.
fn read(known: &Known) -> (String, Option<String>) {
    let changes = known
        .repo
        .as_ref()
        .map(|(_, path)| changes::uncommitted(path));
    match changes {
        None => (known.context(None), None),
        Some(Ok(changes)) => (known.context(Some(&changes)), None),
        Some(Err(error)) => (
            known.context(None),
            Some(format!("The uncommitted changes can't be read. {error}")),
        ),
    }
}

/// The finished text, for the clipboard.
pub fn copy(db: &Db, project_id: i64, repo_id: Option<i64>, question: &str) -> Result<String> {
    let known = db.with(|connection| known(connection, project_id, repo_id))?;
    let prompt = write(&known, question)?;
    db.with(|connection| record(connection, project_id, Local::now().timestamp()))?;
    Ok(prompt)
}

/// Opens the agent in a new terminal window. It is the same as the user
/// starting it there, so it asks them before it changes anything.
pub fn open(
    db: &Db,
    data_dir: &Path,
    project_id: i64,
    repo_id: Option<i64>,
    question: &str,
    agent: ProviderId,
) -> Result<()> {
    let known = db.with(|connection| known(connection, project_id, repo_id))?;
    let prompt = write(&known, question)?;
    let Some((_, repo)) = &known.repo else {
        return Err(AppError::InvalidInput("Link a repo first.".into()));
    };
    if !repo.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "The repo isn't at {} anymore.",
            repo.display()
        )));
    }
    let program = cli::installed(agent)
        .ok_or_else(|| AppError::InvalidInput(format!("{} isn't installed.", agent.name())))?;
    let file = save(&data_dir.join(config::STUCK_FOLDER), &prompt)?;
    terminal::open(repo, &program, &args(agent, &file))?;
    db.with(|connection| record(connection, project_id, Local::now().timestamp()))
}

/// The prompt is in a file because it can be long and hold any character, and a
/// command line can't.
fn args(agent: ProviderId, file: &Path) -> Vec<String> {
    let mut args = vec![format!(
        "I'm stuck on a problem in this repo. Read this file first and do what it says: {}",
        file.display()
    )];
    if agent == ProviderId::Claude {
        // Lets it read the file without asking. This option takes everything
        // after it, so it has to come last.
        let folder = file.parent().unwrap_or(file).display().to_string();
        args.extend(["--add-dir".to_owned(), folder]);
    }
    args
}

fn save(folder: &Path, prompt: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for entry in std::fs::read_dir(folder)?.flatten() {
        let old = entry
            .metadata()
            .and_then(|file| file.modified())
            .ok()
            .and_then(|time| SystemTime::now().duration_since(time).ok())
            .is_some_and(|age| age > Duration::from_secs(config::STUCK_KEEP_SECONDS));
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let file = folder.join(format!("{}.md", Local::now().format("%Y%m%d-%H%M%S-%3f")));
    std::fs::write(&file, prompt)?;
    Ok(file)
}

const INTRO: &str = "\
I'm stuck on a problem in one of my projects. Below is the problem, where I am, and what I \
changed recently.
";

const TASK: &str = "\
## What I need from you

Find the cause before you suggest a fix. Read the code involved and check your idea against it. \
Tell me what the cause is and how you know, then suggest the smallest fix. If you can't be sure, \
say what to check next.
";

fn write(known: &Known, question: &str) -> Result<String> {
    let question = question.trim();
    if question.is_empty() {
        return Err(AppError::InvalidInput("Describe the problem first.".into()));
    }
    if question.chars().count() > config::STUCK_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "That is longer than {} characters. Keep the part with the error.",
            config::STUCK_LENGTH
        )));
    }
    // Longer than any fence in the text itself, so nothing can end it early.
    let longest = question
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    let (context, _) = read(known);
    Ok(format!(
        "{INTRO}\n## The problem\n\n{fence}text\n{question}\n{fence}\n\n{context}\n{TASK}"
    ))
}

/// Copying the prompt and then opening an agent is being stuck once, not twice.
fn record(connection: &Connection, project_id: i64, now: i64) -> Result<()> {
    connection.execute(
        "INSERT INTO stuck_events (project_id, ts) SELECT ?1, ?2 WHERE NOT EXISTS
         (SELECT 1 FROM stuck_events WHERE project_id = ?1 AND ts > ?2 - ?3)",
        (project_id, now, config::STUCK_AGAIN_SECONDS),
    )?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn with_project(check: impl FnOnce(&Db, &Path)) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        git2::Repository::init(&repo).unwrap();
        std::fs::write(repo.join("retry.rs"), "SECRET").unwrap();
        let db = Db::open(&dir.path().join("logbook.db"));
        db.with(|c| {
            c.execute_batch(
                "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'Atlas', '', 0);
                 INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'C:/gone'), (2, 1, '');
                 INSERT INTO commits VALUES
                    ('a', 1, 10, '', 'Old repo', 0, 0, 0, 0),
                    ('b', 2, 20, '', 'Add retry' || char(10) || char(10) || 'It fails.', 0, 0, 0, 0),
                    ('c', 2, 30, '', 'bump', 0, 0, 0, 1);
                 INSERT INTO cards (project_id, session_start, session_end, doing, note, queued)
                 VALUES (1, 0, 1, 'The importer', 'ask Bob', 0);",
            )?;
            c.execute(
                "UPDATE repos SET path = ?1 WHERE id = 2",
                [repo.to_str().unwrap()],
            )?;
            Ok(())
        })
        .unwrap();
        check(&db, dir.path());
    }

    fn events(db: &Db) -> i64 {
        db.with(|c| Ok(c.query_row("SELECT count(*) FROM stuck_events", [], |r| r.get(0))?))
            .unwrap()
    }

    #[test]
    fn the_prompt_holds_the_question_and_the_context() {
        with_project(|db, _| {
            let prompt = copy(db, 1, None, " TypeError\n```js\nx\n```\n").unwrap();
            for part in [
                "````text\nTypeError\n```js\nx\n```\n````\n",
                "Project: Atlas\nI was doing: The importer\nMy note: ask Bob\n",
                "- Add retry\n  It fails.\n",
                "retry.rs (new, not in git yet)",
                "Find the cause before you suggest a fix.",
            ] {
                assert!(prompt.contains(part), "{part}\n---\n{prompt}");
            }
            for part in ["SECRET", "bump", "Old repo", "Broken:"] {
                assert!(!prompt.contains(part), "{part}");
            }
        });
    }

    #[test]
    fn a_missing_repo_still_gives_a_prompt() {
        with_project(|db, _| {
            let found = situation(db, 1, Some(1)).unwrap();
            assert_eq!(found.repo_id, Some(1));
            assert!(found.problem.is_some());
            assert!(found.context.contains("Old repo"));
            assert!(copy(db, 1, Some(1), "help").is_ok());
            assert!(situation(db, 99, None).is_err());
        });
    }

    #[test]
    fn being_stuck_counts_once() {
        with_project(|db, dir| {
            assert!(copy(db, 1, None, "  ").is_err());
            let long = "x".repeat(config::STUCK_LENGTH + 1);
            assert!(copy(db, 1, None, &long).is_err());
            assert!(open(db, dir, 1, Some(1), "help", ProviderId::Claude).is_err());
            assert_eq!(events(db), 0, "nothing was handed over");
            copy(db, 1, None, "help").unwrap();
            copy(db, 1, None, "help").unwrap();
            assert_eq!(events(db), 1);
            let later = Local::now().timestamp() + config::STUCK_AGAIN_SECONDS + 5;
            db.with(|c| record(c, 1, later)).unwrap();
            assert_eq!(events(db), 2);
        });
    }

    #[test]
    fn the_agent_is_pointed_to_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("my stuck");
        let file = save(&folder, "the prompt").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "the prompt");
        let claude = args(ProviderId::Claude, &file);
        assert!(claude[0].ends_with(file.to_str().unwrap()));
        assert_eq!(claude[1..], ["--add-dir", folder.to_str().unwrap()]);
        assert_eq!(args(ProviderId::Codex, &file).len(), 1);

        let week_ago = SystemTime::now() - Duration::from_secs(config::STUCK_KEEP_SECONDS + 60);
        let old = std::fs::File::options().write(true).open(&file).unwrap();
        old.set_modified(week_ago).unwrap();
        drop(old);
        save(&folder, "another").unwrap();
        assert!(!file.exists());
    }
}
