//! Reads repos with libgit2. Nothing here writes to a repo.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use git2::{BranchType, Commit, DiffOptions, Oid, Repository, Sort};

use crate::config;
use crate::error::{AppError, Result};

pub struct CommitRecord {
    pub hash: String,
    pub ts: i64,
    pub author_email: String,
    pub message: String,
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

pub struct Scan {
    pub tips: Vec<String>,
    /// The user's own commits that the last scan hadn't seen, without merges.
    pub commits: Vec<CommitRecord>,
    /// The emails that count as the user in this repo, in lower case.
    pub emails: HashSet<String>,
    /// Set when history was rewritten, or everything was read: the author time
    /// of every commit that is still on a branch.
    pub on_branches: Option<HashMap<String, i64>>,
}

/// Reads all local branches. `known_tips` are the tips from the last scan, or
/// `None` to read everything.
pub fn scan(path: &Path, extra_emails: &[String], known_tips: Option<&[String]>) -> Result<Scan> {
    let repo = Repository::open(path)?;
    let emails = author_emails(&repo, extra_emails);
    let tips = branch_tips(&repo)?;

    let known: Vec<Oid> = known_tips
        .unwrap_or_default()
        .iter()
        .filter_map(|tip| Oid::from_str(tip).ok())
        .collect();
    let still_there = |old: &Oid| {
        tips.iter()
            .any(|new| old == new || repo.graph_descendant_of(*new, *old).unwrap_or(false))
    };
    let read_everything = known_tips.is_none() || !known.iter().all(still_there);

    let mut mine = Vec::new();
    for commit in walk(&repo, &tips, &known)? {
        let commit = commit?;
        let email = String::from_utf8_lossy(commit.author().email_bytes()).to_lowercase();
        if commit.parent_count() <= 1 && emails.contains(&email) {
            mine.push((commit.id(), email));
        }
    }
    let commits = read_all(path, &mine)?;

    let on_branches = if read_everything {
        let mut times = HashMap::new();
        for commit in walk(&repo, &tips, &[])? {
            let commit = commit?;
            times.insert(commit.id().to_string(), commit.author().when().seconds());
        }
        Some(times)
    } else {
        None
    };

    Ok(Scan {
        tips: tips.iter().map(Oid::to_string).collect(),
        commits,
        emails,
        on_branches,
    })
}

fn author_emails(repo: &Repository, extra: &[String]) -> HashSet<String> {
    let configured = repo
        .config()
        .and_then(|mut config| config.snapshot()?.get_string("user.email"));
    extra
        .iter()
        .cloned()
        .chain(configured)
        .map(|email| email.to_lowercase())
        .collect()
}

fn branch_tips(repo: &Repository) -> Result<Vec<Oid>> {
    let mut tips = Vec::new();
    for branch in repo.branches(Some(BranchType::Local))? {
        if let Some(tip) = branch?.0.get().target() {
            tips.push(tip);
        }
    }
    tips.sort_unstable();
    tips.dedup();
    Ok(tips)
}

fn walk<'r>(
    repo: &'r Repository,
    from: &[Oid],
    hide: &[Oid],
) -> Result<impl Iterator<Item = Result<Commit<'r>>> + 'r> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::NONE)?;
    for tip in from {
        walk.push(*tip)?;
    }
    for tip in hide {
        // Git may have deleted a commit that is no longer on a branch.
        let _ = walk.hide(*tip);
    }
    Ok(walk.map(move |id| Ok(repo.find_commit(id?)?)))
}

/// Comparing files is the slow part of an import, so it is shared between CPU
/// cores. Each thread needs its own handle on the repo.
fn read_all(path: &Path, commits: &[(Oid, String)]) -> Result<Vec<CommitRecord>> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let share = commits
        .len()
        .div_ceil(threads)
        .max(config::MIN_COMMITS_PER_THREAD);
    let read_share = &|share: &[(Oid, String)]| -> Result<Vec<CommitRecord>> {
        let repo = Repository::open(path)?;
        share
            .iter()
            .map(|(id, email)| read(&repo, &repo.find_commit(*id)?, email.clone()))
            .collect()
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = commits
            .chunks(share)
            .map(|share| scope.spawn(move || read_share(share)))
            .collect();
        let mut records = Vec::with_capacity(commits.len());
        for worker in workers {
            records.extend(worker.join().map_err(|_| AppError::ScanStopped)??);
        }
        Ok(records)
    })
}

fn read(repo: &Repository, commit: &Commit, author_email: String) -> Result<CommitRecord> {
    // No parent: the first commit, or the oldest one in a shallow clone.
    let before = commit.parent(0).and_then(|parent| parent.tree()).ok();
    let mut options = DiffOptions::new();
    options.context_lines(0).ignore_submodules(true);
    let stats = repo
        .diff_tree_to_tree(before.as_ref(), Some(&commit.tree()?), Some(&mut options))?
        .stats()?;
    Ok(CommitRecord {
        hash: commit.id().to_string(),
        // Author time, because a rebase resets the commit time.
        ts: commit.author().when().seconds(),
        author_email,
        message: String::from_utf8_lossy(commit.message_bytes())
            .trim()
            .to_owned(),
        files_changed: stats.files_changed(),
        insertions: stats.insertions(),
        deletions: stats.deletions(),
    })
}

/// The folder where git keeps branches, shared between worktrees.
pub fn git_dir(path: &Path) -> Result<PathBuf> {
    Ok(Repository::open(path)?.commondir().to_path_buf())
}

/// The folder itself if it is a repo, otherwise the repos up to two levels below.
pub fn find_repos(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    search(folder, config::REPO_SEARCH_DEPTH, &mut found);
    found.sort();
    found
}

fn search(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if Repository::open(folder).is_ok() {
        found.push(dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()));
        return;
    }
    if depth == 0 {
        return;
    }
    // Folders that can't be read are skipped.
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        if !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            search(&entry.path(), depth - 1, found);
        }
    }
}
