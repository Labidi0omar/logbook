use chrono_tz::Europe::Rome;
use git2::{Oid, Repository, Signature, Time};
use tempfile::TempDir;

use super::*;

const ME: &str = "me@example.com";
const HOUR: i64 = 3600;
/// 2026-01-05 10:00 in Rome.
const T0: i64 = 1_767_603_600;

struct Fixture {
    db: Db,
    folder: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let db = Db::open(&folder.path().join("logbook.db"));
        Self { db, folder }
    }

    /// Creates a repo and links it to a project with the same id.
    fn repo(&self, id: i64) -> Repo {
        let path = self.folder.path().join(format!("repo{id}"));
        let git = Repository::init(&path).unwrap();
        git.config().unwrap().set_str("user.email", ME).unwrap();
        self.link(id, &path);
        Repo(git)
    }

    fn link(&self, id: i64, path: &Path) {
        self.db
            .with(|c| {
                c.execute(
                    "INSERT INTO projects (id, name, color, created_at) VALUES (?1, 'P', '', 0)",
                    [id],
                )?;
                c.execute(
                    "INSERT INTO repos (id, project_id, path) VALUES (?1, ?1, ?2)",
                    (id, path.to_str().unwrap()),
                )?;
                Ok(())
            })
            .unwrap();
    }

    fn scan(&self, id: i64) -> bool {
        scan_repo(&self.db, id, T0).unwrap()
    }

    fn set_emails(&self, emails: &[&str]) {
        self.db
            .with(|c| {
                let mut settings = Settings::load(c)?;
                settings.author_emails = emails.iter().map(|e| e.to_string()).collect();
                settings.save(c)?;
                forget_tips(c)
            })
            .unwrap();
    }

    fn messages(&self) -> Vec<String> {
        self.rows("SELECT message FROM commits ORDER BY ts, message")
    }

    fn rows(&self, sql: &str) -> Vec<String> {
        self.db
            .with(|c| {
                let rows = c
                    .prepare(sql)?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                Ok(rows)
            })
            .unwrap()
    }
}

struct Repo(Repository);

impl Repo {
    fn commit(&self, branch: &str, parents: &[Oid], email: &str, ts: i64, message: &str) -> Oid {
        let who = Signature::new("Someone", email, &Time::new(ts, 0)).unwrap();
        let parents: Vec<_> = parents
            .iter()
            .map(|p| self.0.find_commit(*p).unwrap())
            .collect();
        let base = parents.first().map(|p| p.tree().unwrap());
        let mut tree = self.0.treebuilder(base.as_ref()).unwrap();
        let text = format!("{message}\nsecond line\n");
        let blob = self.0.blob(text.as_bytes()).unwrap();
        tree.insert(format!("{}.txt", ts % 50), blob, 0o100644)
            .unwrap();
        let tree = self.0.find_tree(tree.write().unwrap()).unwrap();
        let parents: Vec<_> = parents.iter().collect();
        let id = self
            .0
            .commit(None, &who, &who, message, &tree, &parents)
            .unwrap();
        self.point(branch, id);
        id
    }

    fn point(&self, branch: &str, to: Oid) {
        let name = format!("refs/heads/{branch}");
        self.0.reference(&name, to, true, "test").unwrap();
    }
}

#[test]
fn imports_my_commits_from_every_branch_once() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let first = repo.commit("main", &[], "ME@Example.com", T0, "first");
    let theirs = repo.commit("main", &[first], "other@example.com", T0 + 1, "theirs");
    let mine = repo.commit("feature", &[first], ME, T0 + 2, "on a branch");
    repo.point("same-place", mine);
    repo.commit(
        "main",
        &[theirs, mine],
        ME,
        T0 + 3,
        "a merge with its own words",
    );

    assert!(f.scan(1));
    assert_eq!(f.messages(), ["first", "on a branch"]);
    assert_eq!(
        f.rows("SELECT files_changed || ' ' || insertions || ' ' || deletions FROM commits"),
        ["1 2 0", "1 2 0"]
    );
    assert!(!f.scan(1), "nothing new the second time");
}

#[test]
fn later_scans_add_only_new_commits() {
    let f = Fixture::new();
    let repo = f.repo(1);
    assert!(!f.scan(1), "an empty repo is fine");
    let first = repo.commit("main", &[], ME, T0, "first");
    assert!(f.scan(1));
    repo.commit("main", &[first], ME, T0 + 1, "second");
    assert!(f.scan(1));
    assert_eq!(f.messages(), ["first", "second"]);
}

#[test]
fn an_amended_commit_is_not_counted_twice() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let first = repo.commit("main", &[], ME, T0, "first");
    repo.commit("main", &[first], ME, T0 + 1, "typo");
    f.scan(1);
    repo.commit("main", &[first], ME, T0 + 1, "fixed");
    assert!(f.scan(1));
    assert_eq!(f.messages(), ["first", "fixed"]);
}

#[test]
fn work_on_a_deleted_branch_is_kept() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let first = repo.commit("main", &[], ME, T0, "first");
    repo.commit("feature", &[first], ME, T0 + 1, "experiment");
    f.scan(1);
    let mut branch = repo.0.find_reference("refs/heads/feature").unwrap();
    branch.delete().unwrap();
    f.scan(1);
    assert_eq!(f.messages(), ["first", "experiment"]);
}

#[test]
fn two_links_to_one_history_count_once_and_survive_unlinking() {
    let f = Fixture::new();
    let repo = f.repo(1);
    repo.commit("main", &[], ME, T0, "shared");
    f.link(2, &f.folder.path().join("repo1").join(".git"));
    f.scan(1);
    assert!(!f.scan(2));
    assert_eq!(f.messages(), ["shared"]);
    f.db.with(|c| {
        c.execute("DELETE FROM repos WHERE id = 1", [])?;
        forget_tips(c)
    })
    .unwrap();
    f.scan(2);
    assert_eq!(f.messages(), ["shared"]);
}

#[test]
fn changing_author_emails_adds_and_removes_commits() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let first = repo.commit("main", &[], ME, T0, "first");
    repo.commit("main", &[first], "old@example.com", T0 + 1, "old address");
    f.scan(1);
    assert_eq!(f.messages(), ["first"]);
    f.set_emails(&["OLD@example.com"]);
    f.scan(1);
    assert_eq!(f.messages(), ["first", "old address"]);
    f.set_emails(&[]);
    assert!(f.scan(1));
    assert_eq!(f.messages(), ["first"]);
}

#[test]
fn ignored_commits_add_no_time_until_the_pattern_is_removed() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let first = repo.commit("main", &[], ME, T0, "work");
    repo.commit(
        "main",
        &[first],
        ME,
        T0 + HOUR,
        "chore(deps): update everything",
    );
    f.scan(1);
    let totals = "SELECT commits || ' ' || seconds FROM daily_totals";
    f.db.with(|c| rebuild(c, Rome, T0)).unwrap();
    assert_eq!(f.rows(totals), ["1 1800"]);

    f.db.with(|c| {
        apply_ignore_patterns(c, &[])?;
        rebuild(c, Rome, T0)
    })
    .unwrap();
    assert_eq!(f.rows(totals), ["2 5400"]);
}

#[test]
fn time_on_two_projects_at_once_counts_once_in_the_total() {
    let f = Fixture::new();
    f.repo(1).commit("main", &[], ME, T0, "one");
    f.repo(2).commit("main", &[], ME, T0 + 600, "two");
    f.scan(1);
    f.scan(2);
    f.db.with(|c| rebuild(c, Rome, T0)).unwrap();
    assert_eq!(
        f.rows("SELECT seconds || '' FROM daily_stats"),
        ["1800", "1800"]
    );
    assert_eq!(
        f.rows("SELECT day || ' ' || seconds || ' ' || commits FROM daily_totals"),
        ["2026-01-05 2400 2"]
    );
    let streak_on = |day: &str| f.db.with(|c| streak(c, day.parse().unwrap())).unwrap();
    assert_eq!(streak_on("2026-01-06"), 1);
    assert_eq!(streak_on("2026-01-07"), 0);
}

#[test]
fn twenty_minutes_by_hand_keep_the_streak_without_a_commit() {
    let f = Fixture::new();
    f.repo(1);
    let streak_after = |minutes: i64| {
        f.db.with(|c| {
            c.execute("DELETE FROM timers", [])?;
            c.execute(
                "INSERT INTO timers VALUES (1, 1, ?1, ?1, NULL)",
                [T0 - minutes * 60],
            )?;
            rebuild(c, Rome, T0)?;
            streak(c, "2026-01-05".parse().unwrap())
        })
        .unwrap()
    };
    assert_eq!(streak_after(19), 0);
    assert_eq!(streak_after(20), 1);
    assert_eq!(
        f.rows("SELECT seconds || ' ' || timed_seconds || ' ' || commits FROM daily_totals"),
        ["1200 1200 0"]
    );
}

#[test]
fn time_with_claude_counts_until_it_is_turned_off() {
    let f = Fixture::new();
    f.repo(1);
    f.db.with(|c| {
        c.execute(
            "INSERT INTO chats (project_id, session, day, asked, files, started_at, ended_at, active)
             VALUES (1, 's', '2026-01-05', '[]', '[]', ?1, ?1, ?2)",
            (T0, format!("[[{}, {T0}], [{}, {}]]", T0 - 1500, T0 + HOUR, T0 + HOUR + 600)),
        )?;
        rebuild(c, Rome, T0)
    })
    .unwrap();
    let totals = "SELECT seconds || ' ' || timed_seconds || ' ' || commits FROM daily_totals";
    assert_eq!(f.rows(totals), ["2100 2100 0"]);
    let streak_now = || f.db.with(|c| streak(c, "2026-01-05".parse().unwrap()));
    assert_eq!(streak_now().unwrap(), 1);

    f.db.with(|c| {
        let mut settings = Settings::load(c)?;
        settings.count_chats = false;
        settings.save(c)?;
        rebuild(c, Rome, T0)
    })
    .unwrap();
    assert!(f.rows(totals).is_empty());
    assert_eq!(streak_now().unwrap(), 0);
}

#[test]
fn a_missing_folder_is_reported_and_keeps_the_history() {
    let f = Fixture::new();
    f.repo(1).commit("main", &[], ME, T0, "first");
    f.scan(1);
    let at = |name: &str| f.folder.path().join(name);
    std::fs::rename(at("repo1"), at("moved")).unwrap();
    assert!(!f.scan(1));
    assert_eq!(
        f.rows("SELECT last_error FROM repos"),
        ["Folder not found."]
    );
    assert_eq!(f.messages(), ["first"]);
}

#[test]
fn finds_repos_two_levels_down_but_not_three() {
    let folder = tempfile::tempdir().unwrap();
    for path in ["a", "group/b", "group/deep/c", ".hidden"] {
        Repository::init(folder.path().join(path)).unwrap();
    }
    let names = |start: &Path| -> Vec<String> {
        git::find_repos(start)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(names(folder.path()), ["a", "b"]);
    assert_eq!(names(&folder.path().join("a")), ["a"]);
}

#[test]
#[ignore = "slow: creates 5,000 commits. Run with `npm test -- -- --ignored`"]
fn imports_5000_commits_within_10_seconds() {
    let f = Fixture::new();
    let repo = f.repo(1);
    let mut parent = vec![];
    for n in 0..5000 {
        parent = vec![repo.commit("main", &parent, ME, T0 + n * 3601, &format!("commit {n}"))];
    }
    let start = std::time::Instant::now();
    f.scan(1);
    let scanned = start.elapsed();
    f.db.with(|c| rebuild(c, Rome, T0)).unwrap();
    eprintln!("scan {scanned:?}, with stats {:?}", start.elapsed());
    assert_eq!(f.messages().len(), 5000);
    assert!(start.elapsed().as_secs() < 10);
}
