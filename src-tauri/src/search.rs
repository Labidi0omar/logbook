//! Full-text search over the history, left-off notes, the inbox and commit
//! messages. The index is kept up to date by triggers (see `0005_inbox.sql`).

use rusqlite::Connection;
use serde::Serialize;
use ts_rs::TS;

use crate::config;
use crate::error::Result;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Found {
    pub entries: Vec<Hit>,
    /// What the user asked an AI.
    pub chats: Vec<Hit>,
    /// Ideas and plans.
    pub plan: Vec<Hit>,
    pub cards: Vec<Hit>,
    pub inbox: Vec<Hit>,
    pub commits: Vec<Hit>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Hit {
    /// The id of the entry, card or item, or the commit's hash.
    pub id: String,
    /// The text around the match. Matching and other parts take turns, and the
    /// first one isn't a match (it can be empty).
    pub parts: Vec<String>,
    #[ts(type = "number")]
    pub at: i64,
    pub project_id: Option<i32>,
}

pub fn find(connection: &Connection, query: &str) -> Result<Found> {
    let query = to_match(query);
    Ok(Found {
        entries: hits(
            connection,
            &query,
            "entry",
            "ended_at, project_id FROM search JOIN search_entries USING_ID
             JOIN work_entries ON work_entries.id = CAST(ref AS INTEGER)",
        )?,
        chats: hits(
            connection,
            &query,
            "chat",
            "ended_at, project_id FROM search JOIN search_entries USING_ID
             JOIN chats ON chats.id = CAST(ref AS INTEGER) AND NOT hidden",
        )?,
        plan: hits(
            connection,
            &query,
            "plan",
            "created_at, project_id FROM search JOIN search_entries USING_ID
             JOIN plan_items ON plan_items.id = CAST(ref AS INTEGER)",
        )?,
        cards: hits(
            connection,
            &query,
            "card",
            "session_end, project_id FROM search JOIN search_entries USING_ID
             JOIN cards ON cards.id = CAST(ref AS INTEGER)
                       -- Otherwise it only repeats an entry.
                       AND (entry_id IS NULL OR edited OR note <> '')",
        )?,
        inbox: hits(
            connection,
            &query,
            "inbox",
            "created_at, project_id FROM search JOIN search_entries USING_ID
             JOIN inbox_items ON inbox_items.id = CAST(ref AS INTEGER)
                             -- Otherwise the idea says the same.
                             AND (plan_id IS NULL OR inbox_items.kind <> 'text')",
        )?,
        commits: hits(
            connection,
            &query,
            "commit",
            "ts, project_id FROM search JOIN search_entries USING_ID
             JOIN commits ON hash = ref JOIN repos ON repos.id = repo_id",
        )?,
    })
}

/// Every word has to be there, and the last letters can be missing. Quotes keep
/// FTS5 from reading anything the user types as its own syntax.
fn to_match(query: &str) -> String {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Newest first. `source` gives the time and project of an entry of this kind.
fn hits(connection: &Connection, query: &str, kind: &str, source: &str) -> Result<Vec<Hit>> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let source = source.replace("USING_ID", "ON search_entries.id = search.rowid");
    // char(1) marks both ends of a match, so splitting there takes turns.
    Ok(connection
        .prepare_cached(&format!(
            "SELECT ref, snippet(search, 0, char(1), char(1), '…', 24), {source}
             WHERE search MATCH ?1 AND search_entries.kind = ?2
             ORDER BY 3 DESC LIMIT ?3"
        ))?
        .query_map((query, kind, config::SEARCH_SHOWN), |row| {
            let text: String = row.get(1)?;
            Ok(Hit {
                id: row.get(0)?,
                parts: text.split('\u{1}').map(str::to_owned).collect(),
                at: row.get(2)?,
                project_id: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cards::{self, CardText};
    use crate::db::Db;
    use crate::inbox;

    fn with_data(check: impl FnOnce(&Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'P', '', 0);
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'x');
                     INSERT INTO commits VALUES
                         ('a', 1, 10, '', 'Fix the login retry', 0, 0, 0, 0),
                         ('b', 1, 20, '', 'Login: café theme', 0, 0, 0, 0);",
                )?;
                cards::create(c, 1, 0, 30)?;
                inbox::add_text(c, "Login fails on the phone", None, 40)?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    fn ids(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|hit| hit.id.as_str()).collect()
    }

    #[test]
    fn finds_the_start_of_words_in_all_three_places() {
        with_data(|c| {
            let found = find(c, "logi").unwrap();
            assert_eq!(ids(&found.commits), ["b", "a"], "newest first");
            assert_eq!(found.commits[1].parts, ["Fix the ", "login", " retry"]);
            assert_eq!(found.inbox.len(), 1);
            assert!(found.cards.is_empty());
            assert_eq!(ids(&find(c, "retry LOGIN").unwrap().commits), ["a"]);
            assert_eq!(ids(&find(c, "cafe").unwrap().commits), ["b"]);
        });
    }

    #[test]
    fn the_index_follows_every_change() {
        with_data(|c| {
            let text = CardText {
                next: "Look at parser.rs".into(),
                ..CardText::default()
            };
            cards::write(c, 1, &text, "commits").unwrap();
            assert_eq!(find(c, "parser").unwrap().cards.len(), 1);
            cards::set_note(c, 1, "ask Bob").unwrap();
            assert_eq!(find(c, "bob parser").unwrap().cards.len(), 1);
            cards::edit(
                c,
                1,
                CardText {
                    doing: "Other".into(),
                    ..CardText::default()
                },
            )
            .unwrap();
            assert!(find(c, "parser").unwrap().cards.is_empty());

            let entry = crate::entries::add_note(c, 1, "", "Compass idea", 5).unwrap();
            assert_eq!(find(c, "compass").unwrap().entries.len(), 1);
            crate::entries::set_note(c, entry.into(), "Other").unwrap();
            assert!(find(c, "compass").unwrap().entries.is_empty());

            inbox::set_note(c, 1, "from grandma").unwrap();
            assert_eq!(find(c, "grandma").unwrap().inbox.len(), 1);

            c.execute("DELETE FROM projects", []).unwrap();
            let found = find(c, "login").unwrap();
            assert_eq!((found.commits.len(), found.inbox.len()), (0, 1));
            c.execute(
                "INSERT INTO search (search, rank) VALUES ('integrity-check', 1)",
                [],
            )
            .unwrap();
        });
    }

    #[test]
    fn nothing_typed_is_read_as_search_syntax() {
        with_data(|c| {
            for query in [
                "",
                "  ",
                "\"",
                "login\" OR \"x",
                "a* NEAR(",
                "body:login",
                "-",
                "ß^",
            ] {
                find(c, query).unwrap();
            }
        });
    }
}
