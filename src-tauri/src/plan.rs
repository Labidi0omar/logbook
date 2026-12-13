//! What the user wants to build in a project, next to what is there already.
//! An item and a feature in the history with the same name are the same thing,
//! so a report about it also moves the item.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cards::clip;
use crate::config;
use crate::entries::{self, WorkState};
use crate::error::{AppError, Result};
use crate::inbox::{self, InboxItem};

/// What sort of thing it is to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PlanKind {
    Main,
    Cool,
    /// A whole new part of the app.
    Part,
    Fix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PlanStage {
    Idea,
    Planned,
    Doing,
    /// It was built, and the user still has to try it.
    Testing,
    Done,
}

/// Stores the same words as the UI gets.
macro_rules! stored_as_word {
    ($($kind:ident { $($variant:ident = $word:literal),+ })+) => {$(
        impl ToSql for $kind {
            fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
                match self { $(Self::$variant => $word),+ }.to_sql(to)
            }
        }

        impl FromSql for $kind {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($word => Ok(Self::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }
    )+};
}
stored_as_word! {
    PlanKind { Main = "main", Cool = "cool", Part = "part", Fix = "fix" }
    PlanStage { Idea = "idea", Planned = "planned", Doing = "doing", Testing = "testing", Done = "done" }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PlanItem {
    /// No two items of a project have the same one.
    pub title: String,
    pub note: String,
    pub kind: Option<PlanKind>,
    pub stage: PlanStage,
    /// When something last happened to it.
    #[ts(type = "number")]
    pub at: i64,
    /// What the history says, if it was worked on.
    pub report: Option<PlanReport>,
    pub pictures: Vec<InboxItem>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PlanReport {
    #[serde(skip)]
    entry_id: i64,
    pub state: WorkState,
    pub did: String,
    pub broken: String,
    pub next: String,
    #[ts(type = "number")]
    pub at: i64,
    /// How many times it was worked on.
    pub times: u32,
}

/// Only what is given changes.
#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct PlanEdit {
    pub title: Option<String>,
    pub note: Option<String>,
    pub kind: Option<PlanKind>,
    /// Takes the kind away.
    pub no_kind: bool,
    pub stage: Option<PlanStage>,
}

struct Row {
    id: i32,
    title: String,
    note: String,
    kind: Option<PlanKind>,
    stage: PlanStage,
    stage_at: i64,
    created_at: i64,
}

fn key(title: &str) -> String {
    title.to_lowercase()
}

/// The latest first.
pub fn load(connection: &Connection, data_dir: &Path, project_id: i64) -> Result<Vec<PlanItem>> {
    let mut features = reports(connection, project_id)?;
    let mut pictures = inbox::of_plan(connection, data_dir, project_id)?;
    let mut items: Vec<PlanItem> = rows(connection, project_id)?
        .into_iter()
        .map(|row| {
            let report = features.remove(&key(&row.title)).map(|(_, report)| report);
            PlanItem {
                stage: match &report {
                    Some(report) if report.at > row.stage_at => stage_of(report.state),
                    _ => row.stage,
                },
                at: report
                    .as_ref()
                    .map_or(row.created_at, |report| report.at)
                    .max(row.stage_at),
                title: row.title,
                note: row.note,
                kind: row.kind,
                report,
                pictures: pictures.remove(&row.id).unwrap_or_default(),
            }
        })
        .collect();
    items.extend(features.into_values().map(|(title, report)| PlanItem {
        title,
        note: String::new(),
        kind: None,
        stage: stage_of(report.state),
        at: report.at,
        report: Some(report),
        pictures: Vec::new(),
    }));
    items.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.title.cmp(&b.title)));
    Ok(items)
}

fn stage_of(state: WorkState) -> PlanStage {
    match state {
        WorkState::Works => PlanStage::Done,
        WorkState::Untested => PlanStage::Testing,
        WorkState::Unfinished | WorkState::Broken => PlanStage::Doing,
    }
}

fn rows(connection: &Connection, project_id: i64) -> Result<Vec<Row>> {
    Ok(connection
        .prepare_cached(
            "SELECT id, title, note, kind, stage, stage_at, created_at FROM plan_items
             WHERE project_id = ?1 ORDER BY created_at DESC, id DESC",
        )?
        .query_map([project_id], |row| {
            Ok(Row {
                id: row.get(0)?,
                title: row.get(1)?,
                note: row.get(2)?,
                kind: row.get(3)?,
                stage: row.get(4)?,
                stage_at: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Each feature in the history as its latest report left it, with its name.
fn reports(
    connection: &Connection,
    project_id: i64,
) -> Result<HashMap<String, (String, PlanReport)>> {
    let mut found: HashMap<String, (String, PlanReport)> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT feature, state, did, broken, next, ended_at, id FROM work_entries
         WHERE project_id = ?1 AND state IS NOT NULL AND feature <> ''
         ORDER BY ended_at DESC, id DESC",
    )?;
    let rows = statement.query_map([project_id], |row| {
        let state: String = row.get(1)?;
        Ok((
            row.get::<_, String>(0)?,
            state,
            PlanReport {
                entry_id: row.get(6)?,
                state: WorkState::Works,
                did: row.get(2)?,
                broken: row.get(3)?,
                next: row.get(4)?,
                at: row.get(5)?,
                times: 1,
            },
        ))
    })?;
    for row in rows {
        let (name, state, mut report) = row?;
        if let Some((_, known)) = found.get_mut(&key(&name)) {
            known.times += 1;
            continue;
        }
        report.state = serde_json::from_value(state.into())?;
        found.insert(key(&name), (name, report));
    }
    Ok(found)
}

fn checked(title: &str) -> Result<String> {
    let title = entries::one_line(title);
    if title.is_empty() {
        return Err(AppError::InvalidInput("Give the idea a name.".into()));
    }
    Ok(title)
}

/// Fails if there is an item or a feature with this name.
fn check_new(connection: &Connection, project_id: i64, title: &str) -> Result<()> {
    let wanted = key(title);
    if reports(connection, project_id)?.contains_key(&wanted)
        || rows(connection, project_id)?
            .iter()
            .any(|row| key(&row.title) == wanted)
    {
        return Err(AppError::InvalidInput(format!(
            "“{title}” is in the plan already."
        )));
    }
    Ok(())
}

fn insert(
    connection: &Connection,
    project_id: i64,
    title: &str,
    stage: PlanStage,
    stage_at: i64,
    now: i64,
) -> Result<i64> {
    connection.execute(
        "INSERT INTO plan_items (project_id, title, stage, stage_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (project_id, title, stage, stage_at, now),
    )?;
    Ok(connection.last_insert_rowid())
}

pub fn add(
    connection: &Connection,
    project_id: i64,
    text: &str,
    kind: Option<PlanKind>,
    stage: PlanStage,
    now: i64,
) -> Result<i64> {
    let title = checked(text)?;
    check_new(connection, project_id, &title)?;
    let id = insert(connection, project_id, &title, stage, now, now)?;
    connection.execute(
        "UPDATE plan_items SET kind = ?2, kind_chosen = ?2 IS NOT NULL WHERE id = ?1",
        (id, kind),
    )?;
    // Nothing of a long idea gets lost.
    if text.split_whitespace().ne(title.split_whitespace()) {
        set_note(connection, id, text)?;
    }
    Ok(id)
}

/// Makes an idea of something in the inbox. The text becomes the note if the
/// title doesn't say all of it, and the item goes to the project.
pub fn add_from_inbox(
    connection: &mut Connection,
    item_id: i64,
    project_id: i64,
    title: &str,
    kind: Option<PlanKind>,
    now: i64,
) -> Result<()> {
    let transaction = connection.transaction()?;
    let text: Option<String> = transaction
        .query_row(
            "SELECT text FROM inbox_items WHERE id = ?1",
            [item_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::InvalidInput("That isn't in the inbox anymore.".into()))?;
    let id = add(&transaction, project_id, title, kind, PlanStage::Idea, now)?;
    let text = text.unwrap_or_default();
    if entries::one_line(&text) != entries::one_line(title) {
        set_note(&transaction, id, &text)?;
    }
    inbox::set_project(&transaction, item_id, Some(project_id))?;
    transaction.execute(
        "UPDATE inbox_items SET plan_id = ?2 WHERE id = ?1",
        (item_id, id),
    )?;
    transaction.commit()?;
    Ok(())
}

fn set_note(connection: &Connection, id: i64, note: &str) -> Result<()> {
    connection.execute(
        "UPDATE plan_items SET note = ?2 WHERE id = ?1",
        (id, clip(note.trim(), config::INBOX_TEXT_LENGTH)),
    )?;
    Ok(())
}

/// `title` says which one. A feature that only the history knows gets a row.
pub fn edit(
    connection: &mut Connection,
    project_id: i64,
    title: &str,
    edit: &PlanEdit,
    now: i64,
) -> Result<()> {
    let transaction = connection.transaction()?;
    let wanted = key(title);
    let row = rows(&transaction, project_id)?
        .into_iter()
        .find(|row| key(&row.title) == wanted);
    let feature = reports(&transaction, project_id)?.remove(&wanted);
    let id = match (&row, &feature) {
        (Some(row), _) => i64::from(row.id),
        // At 0, so that the history still says how it stands.
        (None, Some((name, report))) => insert(
            &transaction,
            project_id,
            name,
            stage_of(report.state),
            0,
            now,
        )?,
        (None, None) => return Err(gone()),
    };
    if let Some(new) = &edit.title {
        let new = checked(new)?;
        if feature.is_some() {
            return Err(AppError::InvalidInput(
                "This is in the history already, so it keeps its name.".into(),
            ));
        }
        if key(&new) != wanted {
            check_new(&transaction, project_id, &new)?;
        }
        transaction.execute("UPDATE plan_items SET title = ?2 WHERE id = ?1", (id, new))?;
    }
    if let Some(note) = &edit.note {
        set_note(&transaction, id, note)?;
    }
    if edit.kind.is_some() || edit.no_kind {
        transaction.execute(
            "UPDATE plan_items SET kind = ?2, kind_chosen = 1 WHERE id = ?1",
            (id, edit.kind),
        )?;
    }
    if let Some(stage) = edit.stage {
        transaction.execute(
            "UPDATE plan_items SET stage = ?2, stage_at = ?3 WHERE id = ?1",
            (id, stage, now),
        )?;
        // The user tried it, and the history should say so too.
        if let Some((_, report)) = &feature {
            if stage == PlanStage::Done && report.state == WorkState::Untested {
                entries::set_state(&transaction, report.entry_id, WorkState::Works)?;
            }
        }
    }
    transaction.commit()?;
    Ok(())
}

/// What an AI thinks a feature is. It only counts if the feature has no tag yet
/// and the user didn't say that it should have none.
pub fn suggest_kind(
    connection: &Connection,
    project_id: i64,
    feature: &str,
    kind: PlanKind,
    now: i64,
) -> Result<()> {
    let title = entries::one_line(feature);
    let wanted = key(&title);
    let row = rows(connection, project_id)?
        .into_iter()
        .find(|row| key(&row.title) == wanted);
    let id = match row {
        Some(row) => i64::from(row.id),
        // At 0, so that the history still says how it stands.
        None => insert(connection, project_id, &title, PlanStage::Doing, 0, now)?,
    };
    connection.execute(
        "UPDATE plan_items SET kind = ?2 WHERE id = ?1 AND kind IS NULL AND NOT kind_chosen",
        (id, kind),
    )?;
    Ok(())
}

fn gone() -> AppError {
    AppError::InvalidInput("That isn't in the plan anymore.".into())
}

/// Only what wasn't worked on yet: the rest is in the history.
pub fn delete(connection: &Connection, project_id: i64, title: &str) -> Result<()> {
    let wanted = key(title);
    let row = rows(connection, project_id)?
        .into_iter()
        .find(|row| key(&row.title) == wanted)
        .ok_or_else(gone)?;
    connection.execute("DELETE FROM plan_items WHERE id = ?1", [row.id])?;
    Ok(())
}

/// The names an AI should use when it builds one of them, the next ones first.
pub fn waiting(connection: &Connection, project_id: i64) -> Result<Vec<String>> {
    let features = reports(connection, project_id)?;
    let mut rows = rows(connection, project_id)?;
    rows.retain(|row| row.stage != PlanStage::Done && !features.contains_key(&key(&row.title)));
    rows.sort_by_key(|row| row.stage == PlanStage::Idea);
    rows.truncate(config::KNOWN_PLANS);
    Ok(rows
        .into_iter()
        .map(|row| format!("{} (planned)", row.title))
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::days::Calendar;
    use crate::db::Db;
    use crate::entries::{log, Logged};
    use chrono_tz::Europe::Rome;

    /// 2026-01-05 10:00 in Rome.
    const T: i64 = 1_767_603_600;

    fn with_data(check: impl FnOnce(&mut Connection, &Path)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at)
                     VALUES (1, 'One', '', 0), (2, 'Two', '', 0);
                     INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one');",
                )?;
                check(c, dir.path());
                Ok(())
            })
            .unwrap();
    }

    fn report(c: &mut Connection, feature: &str, state: WorkState, at: i64) {
        let calendar = Calendar {
            zone: Rome,
            cutoff_hour: 4,
        };
        let logged = Logged {
            repo: "one".into(),
            session: "s".into(),
            source: "claude".into(),
            feature: feature.into(),
            state,
            kind: None,
            did: "did it".into(),
            broken: String::new(),
            next: String::new(),
            since: at,
            at,
            day: None,
        };
        assert!(log(c, &calendar, &logged).unwrap());
    }

    fn idea(c: &Connection, title: &str, now: i64) {
        add(c, 1, title, None, PlanStage::Idea, now).unwrap();
    }

    fn stage(stage: PlanStage) -> PlanEdit {
        PlanEdit {
            stage: Some(stage),
            ..PlanEdit::default()
        }
    }

    fn stages(c: &Connection, dir: &Path) -> Vec<(String, PlanStage)> {
        let items = load(c, dir, 1).unwrap();
        items.into_iter().map(|i| (i.title, i.stage)).collect()
    }

    #[test]
    fn reports_move_an_item_until_the_user_does() {
        with_data(|c, dir| {
            idea(c, "Dark mode", T);
            assert_eq!(stages(c, dir), [("Dark mode".into(), PlanStage::Idea)]);
            report(c, "dark MODE", WorkState::Unfinished, T + 10);
            assert_eq!(stages(c, dir), [("Dark mode".into(), PlanStage::Doing)]);
            report(c, "Dark mode", WorkState::Works, T + 20);
            assert_eq!(stages(c, dir), [("Dark mode".into(), PlanStage::Done)]);

            edit(c, 1, "Dark mode", &stage(PlanStage::Planned), T + 30).unwrap();
            assert_eq!(stages(c, dir), [("Dark mode".into(), PlanStage::Planned)]);
            report(c, "Dark mode", WorkState::Broken, T + 40);
            assert_eq!(stages(c, dir), [("Dark mode".into(), PlanStage::Doing)]);
        });
    }

    #[test]
    fn an_ai_only_tags_what_the_user_left_open() {
        with_data(|c, dir| {
            report(c, "Login", WorkState::Works, T);
            add(c, 1, "Export", None, PlanStage::Idea, T).unwrap();
            let kinds = |c: &Connection| -> Vec<_> {
                let mut items = load(c, dir, 1).unwrap();
                items.sort_by(|a, b| a.title.cmp(&b.title));
                items.iter().map(|item| (item.kind, item.stage)).collect()
            };
            suggest_kind(c, 1, "login", PlanKind::Main, T).unwrap();
            suggest_kind(c, 1, "Export", PlanKind::Cool, T).unwrap();
            let first = [
                (Some(PlanKind::Cool), PlanStage::Idea),
                (Some(PlanKind::Main), PlanStage::Done),
            ];
            assert_eq!(kinds(c), first);
            // It doesn't change its mind with every report.
            suggest_kind(c, 1, "Export", PlanKind::Fix, T).unwrap();
            assert_eq!(kinds(c), first);

            let none = PlanEdit {
                no_kind: true,
                ..PlanEdit::default()
            };
            edit(c, 1, "Export", &none, T).unwrap();
            suggest_kind(c, 1, "Export", PlanKind::Fix, T).unwrap();
            assert_eq!(kinds(c)[0].0, None);
        });
    }

    #[test]
    fn what_the_user_tried_also_works_in_the_history() {
        with_data(|c, dir| {
            report(c, "Login", WorkState::Untested, T);
            report(c, "Export", WorkState::Broken, T - 1);
            assert_eq!(
                stages(c, dir),
                [
                    ("Login".into(), PlanStage::Testing),
                    ("Export".into(), PlanStage::Doing)
                ]
            );
            edit(c, 1, "Login", &stage(PlanStage::Done), T + 2).unwrap();
            edit(c, 1, "Export", &stage(PlanStage::Done), T + 1).unwrap();
            let items = load(c, dir, 1).unwrap();
            let states: Vec<_> = items
                .iter()
                .map(|i| i.report.as_ref().unwrap().state)
                .collect();
            assert_eq!(states, [WorkState::Works, WorkState::Broken]);
            assert!(items.iter().all(|item| item.stage == PlanStage::Done));
        });
    }

    #[test]
    fn features_of_the_history_can_be_sorted() {
        with_data(|c, dir| {
            report(c, "Login", WorkState::Unfinished, T);
            let kind = PlanEdit {
                kind: Some(PlanKind::Main),
                ..PlanEdit::default()
            };
            edit(c, 1, "Login", &kind, T + 100).unwrap();
            // Sorting says nothing about how it stands.
            report(c, "Login", WorkState::Works, T + 50);
            let items = load(c, dir, 1).unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].kind, Some(PlanKind::Main));
            assert_eq!(items[0].stage, PlanStage::Done);
            assert!(load(c, dir, 2).unwrap().is_empty());

            let none = PlanEdit {
                no_kind: true,
                ..PlanEdit::default()
            };
            edit(c, 1, "Login", &none, T).unwrap();
            assert_eq!(load(c, dir, 1).unwrap()[0].kind, None);
        });
    }

    #[test]
    fn a_name_is_there_once() {
        with_data(|c, dir| {
            report(c, "Login", WorkState::Works, T);
            idea(c, "  Öl \n preis ", T);
            assert!(add(c, 1, "login", None, PlanStage::Idea, T).is_err());
            assert!(add(c, 1, "öl Preis", None, PlanStage::Idea, T).is_err());
            assert!(add(c, 1, " ", None, PlanStage::Idea, T).is_err());
            let long = "word ".repeat(100);
            add(c, 2, &long, None, PlanStage::Idea, T).unwrap();
            assert_eq!(load(c, dir, 2).unwrap()[0].note, long.trim());

            let name = |title: &str| PlanEdit {
                title: Some(title.into()),
                ..PlanEdit::default()
            };
            edit(c, 1, "Öl preis", &name("ÖL Preis"), T).unwrap();
            assert!(edit(c, 1, "ÖL Preis", &name("LOGIN"), T).is_err());
            assert!(edit(c, 1, "Login", &name("Sign in"), T).is_err());
            // Nothing of a failed change stays.
            assert_eq!(rows(c, 1).unwrap().len(), 1);
            assert_eq!(stages(c, dir).len(), 2);
            delete(c, 1, "öl preis").unwrap();
            assert!(delete(c, 1, "Login").is_err());
            assert_eq!(stages(c, dir).len(), 1);
        });
    }

    #[test]
    fn an_idea_keeps_what_it_was_made_from() {
        with_data(|c, dir| {
            inbox::add_text(c, "Yearly recap\nlike the music apps", None, T).unwrap();
            inbox::add_text(c, "Sounds", None, T).unwrap();
            add_from_inbox(c, 1, 1, "Yearly recap", Some(PlanKind::Cool), T).unwrap();
            add_from_inbox(c, 2, 1, "Sounds", None, T + 1).unwrap();
            assert!(add_from_inbox(c, 9, 1, "Gone", None, T).is_err());

            let items = load(c, dir, 1).unwrap();
            assert_eq!(items[0].note, "", "the title says all of it");
            assert_eq!(items[1].note, "Yearly recap\nlike the music apps");
            assert_eq!(items[1].pictures.len(), 1);
            assert_eq!(inbox::unsorted_count(c).unwrap(), 0);

            // It isn't about this idea in another project.
            inbox::set_project(c, 1, Some(2)).unwrap();
            assert!(load(c, dir, 1).unwrap()[1].pictures.is_empty());
        });
    }

    #[test]
    fn an_ai_hears_what_is_planned() {
        with_data(|c, _| {
            idea(c, "Later", T);
            add(c, 1, "Soon", None, PlanStage::Planned, T - 5).unwrap();
            add(c, 1, "By hand", None, PlanStage::Done, T).unwrap();
            idea(c, "Login", T);
            report(c, "Login", WorkState::Works, T + 1);
            assert_eq!(
                waiting(c, 1).unwrap(),
                ["Soon (planned)", "Later (planned)"]
            );
        });
    }
}
