//! Stores what the scans find and keeps the derived tables up to date.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use chrono::{NaiveDate, TimeZone};
use regex::RegexSet;
use rusqlite::{Connection, OptionalExtension};

use crate::config;
use crate::days::{self, Calendar};
use crate::db::Db;
use crate::error::Result;
use crate::git::{self, Scan};
use crate::settings::Settings;
use crate::{github, sessions};

/// Reads one repo and stores the result. Returns whether any commit changed.
pub fn scan_repo(db: &Db, repo_id: i64, now: i64) -> Result<bool> {
    let found = db.with(|connection| {
        let repo = connection
            .query_row(
                "SELECT path, tips FROM repos WHERE id = ?1",
                [repo_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()?;
        let settings = Settings::load(connection)?;
        let account = github::account(connection)?;
        let mut emails = settings.author_emails.clone();
        emails.extend(account.into_iter().flat_map(|account| account.emails));
        Ok(repo.map(|(path, tips)| (path, tips, settings, emails)))
    })?;
    let Some((path, tips, settings, emails)) = found else {
        return Ok(false);
    };
    let known: Option<Vec<String>> = tips.as_deref().and_then(|t| serde_json::from_str(t).ok());

    // The slow part runs without holding the database.
    let path = Path::new(&path);
    let scan = if path.is_dir() {
        git::scan(path, &emails, known.as_deref()).map_err(|e| e.to_string())
    } else {
        Err("Folder not found.".to_owned())
    };

    db.with(|connection| match &scan {
        Ok(scan) => store(connection, repo_id, tips.as_deref(), scan, &settings, now),
        Err(reason) => {
            connection.execute(
                "UPDATE repos SET last_error = ?2 WHERE id = ?1",
                (repo_id, reason),
            )?;
            Ok(false)
        }
    })
}

fn store(
    connection: &mut Connection,
    repo_id: i64,
    tips_before: Option<&str>,
    scan: &Scan,
    settings: &Settings,
    now: i64,
) -> Result<bool> {
    let ignore = RegexSet::new(&settings.ignore_patterns)?;
    let transaction = connection.transaction()?;
    let mut changed = 0;

    let problem = scan.emails.is_empty().then_some(
        "No email in your git config. Sign in with GitHub or add your email in Settings.",
    );
    // `tips IS ?5` fails if the repo was unlinked, or marked for a full read,
    // while this scan ran. Its result is out of date then, and another scan follows.
    let current = transaction.execute(
        "UPDATE repos SET last_scanned_at = ?2, tips = ?3, last_error = ?4
         WHERE id = ?1 AND tips IS ?5",
        (
            repo_id,
            now,
            serde_json::to_string(&scan.tips)?,
            problem,
            tips_before,
        ),
    )?;
    if current == 0 {
        return Ok(false);
    }

    if let Some(on_branches) = &scan.on_branches {
        // Amending or rebasing gives a commit a new hash but keeps its author
        // time. Drop the old copy. Commits from a deleted branch have no new
        // copy and stay, because that work did happen.
        let times: HashSet<i64> = on_branches.values().copied().collect();
        let stored = transaction
            .prepare("SELECT hash, ts, author_email FROM commits WHERE repo_id = ?1")?
            .query_map([repo_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<Vec<(String, i64, String)>>>()?;
        for (hash, ts, email) in stored {
            let replaced = !on_branches.contains_key(&hash) && times.contains(&ts);
            let not_mine = tips_before.is_none() && !scan.emails.contains(&email);
            if replaced || not_mine {
                changed += transaction.execute("DELETE FROM commits WHERE hash = ?1", [hash])?;
            }
        }
    }

    for commit in &scan.commits {
        changed += transaction
            .prepare_cached(
                "INSERT INTO commits (hash, repo_id, ts, author_email, message,
                                      files_changed, insertions, deletions, is_ignored)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (hash) DO NOTHING",
            )?
            .execute((
                &commit.hash,
                repo_id,
                commit.ts,
                &commit.author_email,
                &commit.message,
                commit.files_changed,
                commit.insertions,
                commit.deletions,
                ignore.is_match(&commit.message),
            ))?;
    }
    transaction.commit()?;
    Ok(changed > 0)
}

/// Makes the next scan of every repo read its whole history again. Needed when
/// the author emails change, or when a removed repo may share commits with another.
pub fn forget_tips(connection: &Connection) -> Result<()> {
    connection.execute("UPDATE repos SET tips = NULL", [])?;
    Ok(())
}

pub fn apply_ignore_patterns(connection: &mut Connection, patterns: &[String]) -> Result<()> {
    let ignore = RegexSet::new(patterns)?;
    let transaction = connection.transaction()?;
    let commits = transaction
        .prepare("SELECT hash, message, is_ignored FROM commits")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(String, String, bool)>>>()?;
    for (hash, message, was_ignored) in commits {
        let is_ignored = ignore.is_match(&message);
        if is_ignored != was_ignored {
            transaction.execute(
                "UPDATE commits SET is_ignored = ?2 WHERE hash = ?1",
                (hash, is_ignored),
            )?;
        }
    }
    transaction.commit()?;
    Ok(())
}

#[derive(Default)]
struct Tally {
    seconds: i64,
    commits: u32,
    timed_seconds: i64,
}

type Span = (i64, i64);

/// What is known about one project's time.
#[derive(Default)]
struct Work {
    commits: Vec<i64>,
    timers: Vec<Span>,
    chats: Vec<Span>,
}

/// Recomputes sessions and daily numbers from the stored commits, the sessions
/// started by hand and the time with Claude Code. A running session counts up to
/// `now`.
pub fn rebuild<Tz: TimeZone>(connection: &mut Connection, zone: Tz, now: i64) -> Result<()> {
    let settings = Settings::load(connection)?;
    let calendar = Calendar {
        zone,
        cutoff_hour: settings.day_cutoff_hour,
    };
    let transaction = connection.transaction()?;

    let commit_times = transaction
        .prepare(
            "SELECT repos.project_id, commits.ts FROM commits
             JOIN repos ON repos.id = commits.repo_id
             WHERE NOT commits.is_ignored ORDER BY commits.ts",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    let timers = transaction
        .prepare(
            "SELECT project_id, start_ts, max(start_ts, coalesce(end_ts, ?1))
             FROM timers ORDER BY start_ts",
        )?
        .query_map([now], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
        .collect::<rusqlite::Result<Vec<(i64, Span)>>>()?;
    let chats = transaction
        .prepare(
            "SELECT project_id, span.value ->> 0, span.value ->> 1
             FROM chats, json_each(chats.active) AS span WHERE ?1 AND NOT hidden",
        )?
        .query_map([settings.count_chats], |row| {
            Ok((row.get(0)?, (row.get(1)?, row.get(2)?)))
        })?
        .collect::<rusqlite::Result<Vec<(i64, Span)>>>()?;
    let mut by_project: BTreeMap<i64, Work> = BTreeMap::new();
    for (project, ts) in commit_times {
        by_project.entry(project).or_default().commits.push(ts);
    }
    // Measured, and not only guessed from commits.
    let mut measured: Vec<Span> = Vec::new();
    for (project, span) in timers {
        by_project.entry(project).or_default().timers.push(span);
        measured.push(span);
    }
    for (project, span) in chats {
        by_project.entry(project).or_default().chats.push(span);
        measured.push(span);
    }

    transaction.execute_batch(
        "DELETE FROM sessions; DELETE FROM daily_stats; DELETE FROM daily_totals;",
    )?;
    let mut spans = Vec::new();
    let mut totals: BTreeMap<NaiveDate, Tally> = BTreeMap::new();
    for (project, work) in &by_project {
        let mut daily: BTreeMap<NaiveDate, Tally> = BTreeMap::new();
        for ts in &work.commits {
            let day = calendar.day_of(*ts);
            daily.entry(day).or_default().commits += 1;
            totals.entry(day).or_default().commits += 1;
        }
        for session in sessions::combine(
            &work.commits,
            &work.timers,
            &work.chats,
            settings.session_gap_minutes,
            settings.session_lead_in_minutes,
        ) {
            transaction
                .prepare_cached(
                    "INSERT INTO sessions (project_id, start_ts, end_ts, commits, timed)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute((
                    project,
                    session.start,
                    session.end,
                    session.commits,
                    session.timed,
                ))?;
            for (day, seconds) in calendar.split(session.start, session.end) {
                daily.entry(day).or_default().seconds += seconds;
            }
            spans.push((session.start, session.end));
        }
        for (day, tally) in daily {
            transaction
                .prepare_cached(
                    "INSERT INTO daily_stats (day, project_id, seconds, commits)
                     VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute((day.to_string(), project, tally.seconds, tally.commits))?;
        }
    }
    for (start, end) in sessions::union(spans) {
        for (day, seconds) in calendar.split(start, end) {
            totals.entry(day).or_default().seconds += seconds;
        }
    }
    for (start, end) in sessions::union(measured) {
        for (day, seconds) in calendar.split(start, end) {
            totals.entry(day).or_default().timed_seconds += seconds;
        }
    }
    for (day, tally) in totals {
        transaction
            .prepare_cached(
                "INSERT INTO daily_totals (day, seconds, commits, timed_seconds)
                 VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute((
                day.to_string(),
                tally.seconds,
                tally.commits,
                tally.timed_seconds,
            ))?;
    }
    transaction.commit()?;
    Ok(())
}

pub fn streak(connection: &Connection, today: NaiveDate) -> Result<u32> {
    let days = connection
        .prepare("SELECT day FROM daily_totals WHERE commits > 0 OR timed_seconds >= ?1")?
        .query_map([config::STREAK_TIMED_MINUTES * 60], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let active: BTreeSet<NaiveDate> = days.iter().filter_map(|day| day.parse().ok()).collect();
    Ok(days::streak(&active, today))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
