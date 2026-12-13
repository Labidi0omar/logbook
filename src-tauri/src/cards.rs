//! Left-off cards: one short note per finished session.

use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config;
use crate::error::{AppError, Result};
use crate::settings::Settings;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Card {
    pub id: i32,
    #[ts(type = "number")]
    pub session_start: i64,
    #[ts(type = "number")]
    pub session_end: i64,
    pub text: CardText,
    /// The user's own line.
    pub note: String,
    /// `commits` (no AI), `claude`, `codex`, `api` or `other`.
    pub source: String,
    pub edited: bool,
    /// Still being written.
    pub queued: bool,
    pub problem: Option<String>,
}

/// The three lines. An AI provider answers with exactly this as JSON.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CardText {
    pub doing: String,
    pub broken: String,
    pub next: String,
}

impl CardText {
    /// One line each, and never longer than a card can show.
    pub fn cleaned(self) -> Self {
        let clean = |text: String| {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            clip(&line, config::CARD_LINE_LENGTH)
        };
        Self {
            doing: clean(self.doing),
            broken: clean(self.broken),
            next: clean(self.next),
        }
    }
}

/// Cuts text to at most `length` characters.
pub fn clip(text: &str, length: usize) -> String {
    match text.char_indices().nth(length) {
        None => text.to_owned(),
        Some(_) => {
            let kept: String = text.chars().take(length.saturating_sub(1)).collect();
            format!("{}…", kept.trim_end())
        }
    }
}

const COLUMNS: &str = "id, session_start, session_end, doing, broken, next, note, source,
                       edited, queued, problem";

fn from_row(row: &Row) -> rusqlite::Result<Card> {
    Ok(Card {
        id: row.get(0)?,
        session_start: row.get(1)?,
        session_end: row.get(2)?,
        text: CardText {
            doing: row.get(3)?,
            broken: row.get(4)?,
            next: row.get(5)?,
        },
        note: row.get(6)?,
        source: row.get(7)?,
        edited: row.get(8)?,
        queued: row.get(9)?,
        problem: row.get(10)?,
    })
}

/// Newest first.
pub fn of_project(connection: &Connection, project_id: i64, limit: u32) -> Result<Vec<Card>> {
    Ok(connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM cards WHERE project_id = ?1
             ORDER BY session_end DESC, id DESC LIMIT ?2"
        ))?
        .query_map((project_id, limit), from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

/// The card before this one, for the AI to build on.
pub fn before(connection: &Connection, project_id: i64, card: &Card) -> Result<Option<Card>> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM cards
                 WHERE project_id = ?1 AND id <> ?2 AND session_end <= ?3 AND NOT queued
                 ORDER BY session_end DESC, id DESC LIMIT 1"
            ),
            (project_id, card.id, card.session_end),
            from_row,
        )
        .optional()?)
}

/// Queues a card for a session that just ended.
pub fn create(connection: &Connection, project_id: i64, start: i64, end: i64) -> Result<()> {
    connection.execute(
        "INSERT INTO cards (project_id, session_start, session_end) VALUES (?1, ?2, ?3)",
        (project_id, start, end),
    )?;
    Ok(())
}

/// Writes or updates the card that tells what an entry in the history says.
pub fn from_entry(connection: &Connection, entry_id: i64) -> Result<()> {
    let (project, start, end, source, text) = connection.query_row(
        "SELECT project_id, started_at, ended_at, source, feature, did, broken, next
         FROM work_entries WHERE id = ?1",
        [entry_id],
        |row| {
            let (feature, did): (String, String) = (row.get(4)?, row.get(5)?);
            let text = CardText {
                doing: format!("{feature}: {did}"),
                broken: row.get(6)?,
                next: row.get(7)?,
            };
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                text.cleaned(),
            ))
        },
    )?;
    connection.execute(
        "INSERT INTO cards (project_id, session_start, session_end, doing, broken, next, source,
                            queued, entry_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
         ON CONFLICT (entry_id) DO UPDATE SET
             session_end = excluded.session_end, doing = excluded.doing,
             broken = excluded.broken, next = excluded.next,
             step_done = step_done AND next = excluded.next
         WHERE NOT edited",
        (
            project,
            start,
            end,
            text.doing,
            text.broken,
            text.next,
            source,
            entry_id,
        ),
    )?;
    Ok(())
}

/// What an AI already reported about a card's session, and which one, so that
/// none has to be asked again.
pub fn reported(
    connection: &Connection,
    project_id: i64,
    card: &Card,
) -> Result<Option<(CardText, String)>> {
    let found = connection
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM cards
                 WHERE project_id = ?1 AND entry_id IS NOT NULL AND session_end BETWEEN ?2 AND ?3
                 ORDER BY session_end DESC, id DESC LIMIT 1"
            ),
            (project_id, card.session_start, card.session_end),
            from_row,
        )
        .optional()?;
    Ok(found.map(|card| (card.text, card.source)))
}

/// Queues a card for every project whose latest session, worked out from
/// commits, is over. Returns whether there was one.
pub fn create_for_finished(connection: &Connection, now: i64) -> Result<bool> {
    let settings = Settings::load(connection)?;
    let gap = i64::from(settings.session_gap_minutes) * 60;
    let lead_in = i64::from(settings.session_lead_in_minutes) * 60;
    // Only the latest one: an older session can't say where the user left off,
    // and a first import would otherwise write hundreds of cards. A few minutes
    // right after a session that has a card (say, the commit made after
    // pressing Stop) aren't a new one.
    let created = connection.execute(
        "INSERT INTO cards (project_id, session_start, session_end)
         SELECT project_id, start_ts, end_ts FROM sessions AS latest
         WHERE NOT timed AND commits > 0 AND end_ts + ?2 <= ?1
           -- Time with Claude Code and no commit has nothing to write a card from.
           AND NOT EXISTS (SELECT 1 FROM sessions WHERE project_id = latest.project_id
                           AND start_ts > latest.start_ts AND (timed OR commits > 0))
           AND NOT EXISTS (SELECT 1 FROM cards WHERE project_id = latest.project_id
                           -- Claude Code can go on after the last commit.
                           AND (session_end >= min(latest.end_ts, coalesce(
                                    (SELECT max(ts) FROM commits
                                     JOIN repos ON repos.id = repo_id
                                     WHERE project_id = latest.project_id AND NOT is_ignored),
                                    latest.end_ts))
                                OR (session_end = latest.start_ts
                                    AND latest.end_ts - latest.start_ts < ?3)
                                -- An AI often reports just before the last commit.
                                OR (entry_id IS NOT NULL AND session_end >= latest.start_ts
                                    AND latest.end_ts - session_end < ?3)))",
        (now, gap, lead_in),
    )?;
    Ok(created > 0)
}

/// The oldest card that still has to be written, and its project.
pub fn next_queued(connection: &Connection) -> Result<Option<(i64, Card)>> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS}, project_id FROM cards WHERE queued ORDER BY id LIMIT 1"),
            [],
            |row| Ok((row.get(11)?, from_row(row)?)),
        )
        .optional()?)
}

/// Stores a text written by Logbook or an AI, unless the user wrote their own.
pub fn write(connection: &Connection, id: i32, text: &CardText, source: &str) -> Result<()> {
    connection.execute(
        "UPDATE cards SET doing = ?2, broken = ?3, next = ?4, source = ?5
         WHERE id = ?1 AND NOT edited",
        (id, &text.doing, &text.broken, &text.next, source),
    )?;
    Ok(())
}

pub fn finish(connection: &Connection, id: i32, problem: Option<&str>) -> Result<()> {
    connection.execute(
        "UPDATE cards SET queued = 0, problem = ?2 WHERE id = ?1 AND NOT edited",
        (id, problem),
    )?;
    Ok(())
}

/// The user's own text. From now on nothing overwrites it.
pub fn edit(connection: &Connection, id: i64, text: CardText) -> Result<()> {
    let text = text.cleaned();
    if text == CardText::default() {
        return Err(AppError::InvalidInput("Write at least one line.".into()));
    }
    connection.execute(
        "UPDATE cards SET doing = ?2, broken = ?3, next = ?4, edited = 1, queued = 0,
                          step_done = step_done AND next = ?4,
                          problem = NULL
         WHERE id = ?1",
        (id, text.doing, text.broken, text.next),
    )?;
    Ok(())
}

pub fn set_note(connection: &Connection, id: i64, note: &str) -> Result<()> {
    let note = clip(note.trim(), config::CARD_LINE_LENGTH);
    connection.execute(
        "UPDATE cards SET note = ?2, step_done = step_done AND note = ?2 WHERE id = ?1",
        (id, note),
    )?;
    Ok(())
}

/// What this card says comes next is done, or not after all.
pub fn finish_step(connection: &Connection, id: i64, done: bool) -> Result<()> {
    connection.execute("UPDATE cards SET step_done = ?2 WHERE id = ?1", (id, done))?;
    Ok(())
}

/// Queues a card again, to have the AI write it.
pub fn retry(connection: &Connection, id: i64) -> Result<()> {
    connection.execute(
        "UPDATE cards SET queued = 1, problem = NULL WHERE id = ?1 AND NOT edited",
        [id],
    )?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;

    const MINUTE: i64 = 60;

    fn with_project(check: impl FnOnce(&Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'One', '', 0);",
                )?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    fn session(c: &Connection, start: i64, end: i64, timed: bool) {
        c.execute(
            "INSERT INTO sessions (project_id, start_ts, end_ts, commits, timed)
             VALUES (1, ?1, ?2, 1, ?3)",
            (start * MINUTE, end * MINUTE, timed),
        )
        .unwrap();
    }

    fn line(text: &str) -> CardText {
        CardText {
            doing: text.into(),
            ..CardText::default()
        }
    }

    #[test]
    fn a_session_gets_one_card_after_90_quiet_minutes() {
        with_project(|c| {
            session(c, 0, 60, false);
            session(c, 500, 560, false);
            assert!(!create_for_finished(c, 649 * MINUTE).unwrap());
            assert!(create_for_finished(c, 650 * MINUTE).unwrap());
            assert!(!create_for_finished(c, 650 * MINUTE).unwrap());
            let cards = of_project(c, 1, 10).unwrap();
            assert_eq!(cards.len(), 1, "only the latest session");
            assert_eq!(cards[0].session_end, 560 * MINUTE);
        });
    }

    #[test]
    fn the_commit_right_after_stop_gets_no_card_of_its_own() {
        with_project(|c| {
            session(c, 0, 60, true);
            create(c, 1, 0, 60 * MINUTE).unwrap();
            session(c, 60, 62, false);
            assert!(!create_for_finished(c, 1000 * MINUTE).unwrap());
            // Going on for longer does.
            c.execute(
                "UPDATE sessions SET end_ts = ?1 WHERE NOT timed",
                [120 * MINUTE],
            )
            .unwrap();
            assert!(create_for_finished(c, 1000 * MINUTE).unwrap());
        });
    }

    #[test]
    fn a_session_the_ai_reported_gets_no_second_card() {
        with_project(|c| {
            session(c, 0, 60, false);
            c.execute_batch(
                "INSERT INTO work_entries
                     (id, project_id, source, feature, did, started_at, ended_at)
                 VALUES (1, 1, 'claude', 'Login', 'Fixed it', 0, 3000);",
            )
            .unwrap();
            from_entry(c, 1).unwrap();
            assert!(!create_for_finished(c, 1000 * MINUTE).unwrap());
            // Going on for longer without a report does.
            c.execute("UPDATE sessions SET end_ts = ?1", [120 * MINUTE])
                .unwrap();
            assert!(create_for_finished(c, 1000 * MINUTE).unwrap());
            let (_, card) = next_queued(c).unwrap().unwrap();
            let (text, source) = reported(c, 1, &card).unwrap().unwrap();
            assert_eq!(
                (text.doing.as_str(), source.as_str()),
                ("Login: Fixed it", "claude")
            );
        });
    }

    #[test]
    fn text_the_user_wrote_is_never_overwritten() {
        with_project(|c| {
            create(c, 1, 0, 60).unwrap();
            let (project, card) = next_queued(c).unwrap().unwrap();
            assert_eq!(project, 1);
            set_note(c, card.id.into(), " call Bob ").unwrap();
            write(c, card.id, &line("from the AI"), "claude").unwrap();
            edit(c, card.id.into(), line("  my\nown  words ")).unwrap();
            assert!(next_queued(c).unwrap().is_none());
            write(c, card.id, &line("from the AI again"), "codex").unwrap();
            retry(c, card.id.into()).unwrap();
            let card = &of_project(c, 1, 1).unwrap()[0];
            assert_eq!(card.text.doing, "my own words");
            assert_eq!(
                (card.note.as_str(), card.source.as_str()),
                ("call Bob", "claude")
            );
            assert!(card.edited && !card.queued);
            assert!(edit(c, card.id.into(), line(" ")).is_err());
        });
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        assert_eq!(clip("äöü", 3), "äöü");
        assert_eq!(clip("äöüß", 3), "äö…");
    }
}
