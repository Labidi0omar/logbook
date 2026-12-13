//! Work per day: for the heatmap and the week view, read from the daily tables,
//! and every commit for the git history.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde::Serialize;
use ts_rs::TS;

use crate::config::HEATMAP_WEEKS;
use crate::days::{self, Calendar};
use crate::error::Result;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Day {
    /// `YYYY-MM-DD`
    pub date: String,
    /// Time spent on two projects at once counts once here.
    pub seconds: u32,
    pub commits: u32,
    /// Most time first.
    pub projects: Vec<ProjectShare>,
}

#[derive(Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ProjectShare {
    pub project_id: i32,
    pub seconds: u32,
    pub commits: u32,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Week {
    /// Monday up to and including today.
    pub days: Vec<Day>,
    /// Most time first.
    pub projects: Vec<ProjectShare>,
    pub total: Total,
    /// Last week, up to the same weekday.
    pub before: Total,
}

#[derive(Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Total {
    pub seconds: u32,
    pub commits: u32,
    /// How often the user asked for help with "I'm stuck".
    pub stuck: u32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct GitCommit {
    pub hash: String,
    pub title: String,
    pub insertions: u32,
    pub deletions: u32,
    #[ts(type = "number")]
    pub at: i64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct GitHistory {
    /// Only days with commits, newest first.
    pub days: Vec<GitDay>,
    /// There are older days.
    pub more: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct GitDay {
    /// `YYYY-MM-DD`
    pub date: String,
    pub projects: Vec<ProjectCommits>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ProjectCommits {
    pub project_id: i32,
    /// Newest first.
    pub commits: Vec<GitCommit>,
}

/// The commits since then, newest first, each with its project. Without a
/// `project_id` those of all projects.
pub fn commits_since(
    connection: &Connection,
    project_id: Option<i64>,
    start: i64,
) -> Result<Vec<(i32, GitCommit)>> {
    Ok(connection
        .prepare_cached(
            "SELECT project_id, hash, message, insertions, deletions, ts
             FROM commits JOIN repos ON repos.id = repo_id
             WHERE ts >= ?1 AND NOT is_ignored AND (?2 IS NULL OR project_id = ?2)
             ORDER BY ts DESC",
        )?
        .query_map((start, project_id), |row| {
            let message: String = row.get(2)?;
            let commit = GitCommit {
                hash: row.get(1)?,
                title: message.lines().next().unwrap_or_default().to_owned(),
                insertions: row.get(3)?,
                deletions: row.get(4)?,
                at: row.get(5)?,
            };
            Ok((row.get(0)?, commit))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The commits of the latest `limit` days that have any.
pub fn git<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    project_id: Option<i64>,
    limit: u32,
) -> Result<GitHistory> {
    let dates = connection
        .prepare_cached(
            "SELECT DISTINCT day FROM daily_stats
             WHERE commits > 0 AND (?1 IS NULL OR project_id = ?1)
             ORDER BY day DESC LIMIT ?2",
        )?
        .query_map((project_id, limit.saturating_add(1)), |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let limit = limit as usize;
    let more = dates.len() > limit;
    let oldest = dates.iter().take(limit).next_back();
    let oldest = oldest.and_then(|day| day.parse().ok());
    let commits = match oldest.and_then(|day| calendar.start_of(day)) {
        Some(start) => commits_since(connection, project_id, start)?,
        None => Vec::new(),
    };
    Ok(GitHistory {
        days: by_day(calendar, commits),
        more,
    })
}

/// The latest commits with this text in the title, or with this hash.
pub fn find_commits<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    project_id: Option<i64>,
    text: &str,
) -> Result<GitHistory> {
    let text = text.to_lowercase();
    let mut commits = commits_since(connection, project_id, i64::MIN)?;
    commits.retain(|(_, commit)| {
        commit.title.to_lowercase().contains(&text) || commit.hash.starts_with(&text)
    });
    commits.truncate(crate::config::GIT_SEARCH_SHOWN);
    Ok(GitHistory {
        days: by_day(calendar, commits),
        more: false,
    })
}

fn by_day<Tz: TimeZone>(calendar: &Calendar<Tz>, commits: Vec<(i32, GitCommit)>) -> Vec<GitDay> {
    let mut days: BTreeMap<NaiveDate, Vec<ProjectCommits>> = BTreeMap::new();
    for (project_id, commit) in commits {
        let projects = days.entry(calendar.day_of(commit.at)).or_default();
        match projects.iter_mut().find(|p| p.project_id == project_id) {
            Some(project) => project.commits.push(commit),
            None => projects.push(ProjectCommits {
                project_id,
                commits: vec![commit],
            }),
        }
    }
    let day = |(date, projects): (NaiveDate, _)| GitDay {
        date: date.to_string(),
        projects,
    };
    days.into_iter().rev().map(day).collect()
}

/// Every day the heatmap shows, also the ones without work. The first one is a
/// Monday and the last one is today.
pub fn heatmap(connection: &Connection, today: NaiveDate) -> Result<Vec<Day>> {
    let first = days::monday(today) - Days::new(7 * (HEATMAP_WEEKS - 1));
    between(connection, first, today)
}

pub fn week<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    today: NaiveDate,
) -> Result<Week> {
    let monday = days::monday(today);
    let week_ago = Days::new(7);
    let days = between(connection, monday, today)?;
    let projects = connection
        .prepare(
            "SELECT project_id, sum(seconds) AS time, sum(commits) FROM daily_stats
             WHERE day BETWEEN ?1 AND ?2 GROUP BY project_id ORDER BY time DESC, project_id",
        )?
        .query_map([monday.to_string(), today.to_string()], |row| {
            Ok(ProjectShare {
                project_id: row.get(0)?,
                seconds: row.get(1)?,
                commits: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Week {
        total: Total {
            stuck: stuck(connection, calendar, monday, today)?,
            ..total(&days)
        },
        before: Total {
            stuck: stuck(connection, calendar, monday - week_ago, today - week_ago)?,
            ..total(&between(connection, monday - week_ago, today - week_ago)?)
        },
        days,
        projects,
    })
}

fn total(days: &[Day]) -> Total {
    Total {
        seconds: days.iter().map(|day| day.seconds).sum(),
        commits: days.iter().map(|day| day.commits).sum(),
        stuck: 0,
    }
}

fn stuck<Tz: TimeZone>(
    connection: &Connection,
    calendar: &Calendar<Tz>,
    first: NaiveDate,
    last: NaiveDate,
) -> Result<u32> {
    let range = (
        calendar.start_of(first),
        calendar.start_of(last + Days::new(1)),
    );
    Ok(connection.query_row(
        "SELECT count(*) FROM stuck_events WHERE ts >= ?1 AND ts < ?2",
        range,
        |row| row.get(0),
    )?)
}

fn between(connection: &Connection, first: NaiveDate, last: NaiveDate) -> Result<Vec<Day>> {
    let range = [first.to_string(), last.to_string()];
    let mut totals = connection
        .prepare_cached(
            "SELECT day, seconds, commits FROM daily_totals WHERE day BETWEEN ?1 AND ?2",
        )?
        .query_map(range.clone(), |row| {
            Ok((row.get(0)?, (row.get(1)?, row.get(2)?)))
        })?
        .collect::<rusqlite::Result<HashMap<String, (u32, u32)>>>()?;

    let mut projects: HashMap<String, Vec<ProjectShare>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT day, project_id, seconds, commits FROM daily_stats
         WHERE day BETWEEN ?1 AND ?2 ORDER BY seconds DESC, project_id",
    )?;
    let mut rows = statement.query(range)?;
    while let Some(row) = rows.next()? {
        projects.entry(row.get(0)?).or_default().push(ProjectShare {
            project_id: row.get(1)?,
            seconds: row.get(2)?,
            commits: row.get(3)?,
        });
    }

    Ok(first
        .iter_days()
        .take_while(|day| *day <= last)
        .map(|day| {
            let date = day.to_string();
            let (seconds, commits) = totals.remove(&date).unwrap_or_default();
            Day {
                seconds,
                commits,
                projects: projects.remove(&date).unwrap_or_default(),
                date,
            }
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::Db;
    use chrono_tz::Europe::Rome;

    /// Two projects. 2026-03-30 is a Monday, the day after a clock change.
    fn with_work(check: impl FnOnce(&Connection)) {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("logbook.db"))
            .with(|c| {
                c.execute_batch(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (1, 'One', '', 0), (2, 'Two', '', 0);
                     INSERT INTO daily_stats VALUES
                        ('2026-03-23', 1, 100, 1), ('2026-03-25', 1, 1000, 9),
                        ('2026-03-30', 1, 60, 1), ('2026-03-30', 2, 90, 2),
                        ('2026-03-31', 1, 50, 1), ('2026-04-01', 1, 7777, 7);
                     INSERT INTO daily_totals (day, seconds, commits) VALUES
                        ('2026-03-23', 100, 1), ('2026-03-25', 1000, 9), ('2026-03-30', 120, 3),
                        ('2026-03-31', 50, 1), ('2026-04-01', 7777, 7);",
                )?;
                check(c);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn commits_are_found_by_title_or_hash() {
        with_work(|c| {
            c.execute_batch(
                "INSERT INTO repos (id, project_id, path) VALUES (1, 1, 'one'), (2, 2, 'two');
                 INSERT INTO commits VALUES
                    ('abc1', 1, 1767603600, '', 'Fix the MAP', 0, 0, 0, 0),
                    ('def2', 2, 1767690000, '', 'Draw the map', 0, 0, 0, 0),
                    ('fff3', 2, 1767690000, '', 'Other', 0, 0, 0, 0);",
            )
            .unwrap();
            let calendar = Calendar {
                zone: Rome,
                cutoff_hour: 4,
            };
            let find = |project, text| {
                let days = find_commits(c, &calendar, project, text).unwrap().days;
                let projects = days.into_iter().flat_map(|day| day.projects);
                let commits = projects.flat_map(|project| project.commits);
                commits.map(|commit| commit.hash).collect::<Vec<_>>()
            };
            assert_eq!(find(None, "Map"), ["def2", "abc1"]);
            assert_eq!(find(Some(1), "map"), ["abc1"]);
            assert_eq!(find(None, "FFF3"), ["fff3"]);
            assert!(find(None, "%").is_empty());
        });
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn the_heatmap_has_every_day_from_a_monday_to_today() {
        with_work(|c| {
            let days = heatmap(c, day("2026-03-31")).unwrap();
            assert_eq!(days.len(), 25 * 7 + 2);
            assert_eq!(days[0].date, "2025-10-06");
            assert_eq!(days[0].seconds, 0);
            let monday = &days[25 * 7];
            assert_eq!((monday.date.as_str(), monday.seconds), ("2026-03-30", 120));
            let ids: Vec<_> = monday.projects.iter().map(|p| p.project_id).collect();
            assert_eq!(ids, [2, 1], "most time first");

            assert_eq!(heatmap(c, day("2026-04-05")).unwrap().len(), 26 * 7);
        });
    }

    #[test]
    fn a_week_is_compared_with_the_same_days_of_the_last_one() {
        with_work(|c| {
            let calendar = Calendar {
                zone: Rome,
                cutoff_hour: 4,
            };
            // A night before 04:00 belongs to the day before: two of these are
            // in this week up to Tuesday, and one in the same part of the last.
            for time in [
                "2026-03-30 03:59",
                "2026-03-30 04:00",
                "2026-04-01 03:59",
                "2026-03-25 03:59",
                "2026-03-25 04:00",
            ] {
                let naive = chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M").unwrap();
                let ts = Rome.from_local_datetime(&naive).unwrap().timestamp();
                c.execute(
                    "INSERT INTO stuck_events (project_id, ts) VALUES (1, ?1)",
                    [ts],
                )
                .unwrap();
            }
            let week = week(c, &calendar, day("2026-03-31")).unwrap();
            assert_eq!(week.days.len(), 2);
            // The shared time on Monday counts once in the total, and nothing
            // after today counts at all.
            let expected = Total {
                seconds: 170,
                commits: 4,
                stuck: 2,
            };
            assert_eq!(week.total, expected);
            // Wednesday the 25th is later in the week than today.
            let expected = Total {
                seconds: 100,
                commits: 1,
                stuck: 1,
            };
            assert_eq!(week.before, expected);
            let shares: Vec<_> = week
                .projects
                .iter()
                .map(|p| (p.project_id, p.seconds))
                .collect();
            assert_eq!(shares, [(1, 110), (2, 90)]);
        });
    }
}
