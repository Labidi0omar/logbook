//! What changed in a repo: for the left-off card, and to check that an AI
//! provider changed nothing. Like `git.rs`, this never writes to a repo.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use git2::{Diff, DiffOptions, Oid, Patch, Repository, Status, StatusOptions};

use crate::config;
use crate::error::Result;

#[derive(Debug, Default)]
pub struct Changes {
    /// Most changed first.
    pub files: Vec<FileChange>,
    /// Files git doesn't know yet. Only their names: they may hold secrets.
    pub untracked: Vec<String>,
    /// Most changed files first, cut off at `DIFF_LENGTH`.
    pub diff: String,
}

#[derive(Debug)]
pub struct FileChange {
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

impl Changes {
    /// All changed files, the untracked ones last.
    pub fn names(&self) -> Vec<&str> {
        let tracked = self.files.iter().map(|file| file.path.as_str());
        tracked
            .chain(self.untracked.iter().map(String::as_str))
            .collect()
    }
}

/// Everything that isn't committed yet.
pub fn uncommitted(path: &Path) -> Result<Changes> {
    let repo = Repository::open(path)?;
    if repo.is_bare() {
        return Ok(Changes::default());
    }
    // No HEAD: nothing has been committed yet.
    let head = repo.head().and_then(|head| head.peel_to_tree()).ok();
    let diff = repo.diff_tree_to_workdir_with_index(head.as_ref(), Some(&mut options()))?;
    let mut changes = read(vec![diff])?;
    changes.untracked = repo
        .statuses(Some(
            StatusOptions::new()
                .include_untracked(true)
                .exclude_submodules(true),
        ))?
        .iter()
        .filter(|entry| entry.status().contains(Status::WT_NEW))
        .map(|entry| lossy(entry.path_bytes()))
        .collect();
    Ok(changes)
}

/// What these commits changed, added up.
pub fn committed(path: &Path, hashes: &[String]) -> Result<Changes> {
    let repo = Repository::open(path)?;
    let mut diffs = Vec::new();
    for hash in hashes {
        // A commit that was amended away since may be gone.
        let Ok(commit) = Oid::from_str(hash).and_then(|id| repo.find_commit(id)) else {
            continue;
        };
        let before = commit.parent(0).and_then(|parent| parent.tree()).ok();
        diffs.push(repo.diff_tree_to_tree(
            before.as_ref(),
            Some(&commit.tree()?),
            Some(&mut options()),
        )?);
    }
    read(diffs)
}

fn options() -> DiffOptions {
    let mut options = DiffOptions::new();
    options
        .ignore_submodules(true)
        .max_size(config::DIFF_MAX_FILE_BYTES);
    options
}

fn read(diffs: Vec<Diff>) -> Result<Changes> {
    let mut totals: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut patches = Vec::new();
    for diff in &diffs {
        for index in 0..diff.deltas().len() {
            let Some(delta) = diff.get_delta(index) else {
                continue;
            };
            let file = delta.new_file().path_bytes();
            let name = lossy(file.or(delta.old_file().path_bytes()).unwrap_or_default());
            let total = totals.entry(name).or_default();
            // Binary and very large files have no patch.
            if let Some(mut patch) = Patch::from_diff(diff, index)? {
                let (_, added, removed) = patch.line_stats()?;
                total.0 += added;
                total.1 += removed;
                patches.push((added + removed, lossy(&patch.to_buf()?)));
            }
        }
    }
    let mut files: Vec<FileChange> = totals
        .into_iter()
        .map(|(path, (added, removed))| FileChange {
            path,
            added,
            removed,
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.added + file.removed));

    patches.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    let mut diff = String::new();
    let mut room = config::DIFF_LENGTH;
    for (_, patch) in &patches {
        if room == 0 {
            break;
        }
        let part: String = patch.chars().take(room).collect();
        room -= part.chars().count();
        diff.push_str(&part);
    }
    if room == 0 {
        diff.push_str("\n[cut off here]\n");
    }
    Ok(Changes {
        files,
        untracked: Vec::new(),
        diff,
    })
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The state of a repo: every branch, HEAD, and every file that differs from
/// the last commit. `git status` and HEAD alone would miss a second change to
/// a file that was already modified, so size and time are included.
#[derive(Debug, PartialEq)]
pub struct Snapshot(BTreeMap<String, String>);

pub fn snapshot(path: &Path) -> Result<Snapshot> {
    let repo = Repository::open(path)?;
    let mut state = BTreeMap::new();
    let head = repo.find_reference("HEAD")?;
    let points_to = head
        .symbolic_target()
        .ok()
        .flatten()
        .map(String::from)
        .or_else(|| head.target().map(|id| id.to_string()));
    state.insert("HEAD".to_owned(), points_to.unwrap_or_default());
    for reference in repo.references()? {
        let reference = reference?;
        if let Some(target) = reference.target() {
            let name = format!("the branch or tag {}", lossy(reference.name_bytes()));
            state.insert(name, target.to_string());
        }
    }
    if let Some(folder) = repo.workdir() {
        let mut options = StatusOptions::new();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .exclude_submodules(true);
        for entry in repo.statuses(Some(&mut options))?.iter() {
            let name = lossy(entry.path_bytes());
            let details = std::fs::metadata(folder.join(&name)).ok().map(|file| {
                let changed = file.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                (file.len(), changed)
            });
            state.insert(name, format!("{:?} {details:?}", entry.status()));
        }
    }
    Ok(Snapshot(state))
}

impl Snapshot {
    /// Names everything that differs between two snapshots.
    pub fn differences(&self, after: &Self) -> Vec<String> {
        let mut names: Vec<String> = self
            .0
            .iter()
            .filter(|(name, state)| after.0.get(*name) != Some(state))
            .map(|(name, _)| name.clone())
            .collect();
        names.extend(
            after
                .0
                .keys()
                .filter(|name| !self.0.contains_key(*name))
                .cloned(),
        );
        names
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use git2::{IndexAddOption, Signature};

    fn commit(repo: &Repository, message: &str) -> String {
        let mut index = repo.index().unwrap();
        index.add_all(["."], IndexAddOption::DEFAULT, None).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::now("Someone", "me@example.com").unwrap();
        let parent = repo.head().ok().map(|h| h.peel_to_commit().unwrap());
        repo.commit(
            Some("HEAD"),
            &who,
            &who,
            message,
            &tree,
            &parent.iter().collect::<Vec<_>>(),
        )
        .unwrap()
        .to_string()
    }

    #[test]
    fn lists_changes_with_the_most_changed_file_first() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("small.txt", "a\n");
        write("big.txt", "a\n");
        let first = commit(&repo, "first");
        assert!(uncommitted(dir.path()).unwrap().names().is_empty());

        write("small.txt", "b\n");
        write("big.txt", "1\n2\n3\n");
        write("new.env", "PASSWORD=hunter2\n");
        let changes = uncommitted(dir.path()).unwrap();
        assert_eq!(changes.names(), ["big.txt", "small.txt", "new.env"]);
        assert_eq!((changes.files[0].added, changes.files[0].removed), (3, 1));
        assert!(changes.diff.contains("+b"));
        assert!(!changes.diff.contains("hunter2"), "only the name");

        let second = commit(&repo, "second");
        let changes = committed(dir.path(), &[first, second, "0".repeat(40)]).unwrap();
        assert_eq!(changes.files[0].path, "big.txt");
        assert_eq!(changes.files[0].added, 4);
    }

    #[test]
    fn a_long_diff_is_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        std::fs::write(dir.path().join("a.txt"), "é\n".repeat(20_000)).unwrap();
        let hash = commit(&repo, "first");
        let diff = committed(dir.path(), &[hash]).unwrap().diff;
        assert!(diff.ends_with("[cut off here]\n"));
        assert!(diff.chars().count() < config::DIFF_LENGTH + 50);
    }

    #[test]
    fn a_snapshot_notices_every_kind_of_change() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("a.txt", "one");
        commit(&repo, "first");
        write("a.txt", "already modified");

        let mut before = snapshot(dir.path()).unwrap();
        assert_eq!(before, snapshot(dir.path()).unwrap());
        let mut changed = || {
            let after = snapshot(dir.path()).unwrap();
            let names = before.differences(&after);
            before = after;
            names
        };
        write("a.txt", "modified once more");
        assert_eq!(changed(), ["a.txt"]);
        write("new.txt", "");
        assert_eq!(changed(), ["new.txt"]);
        std::fs::remove_file(dir.path().join("new.txt")).unwrap();
        assert_eq!(changed(), ["new.txt"]);
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("sneaky", &head, false).unwrap();
        assert_eq!(changed(), ["the branch or tag refs/heads/sneaky"]);
        repo.set_head("refs/heads/sneaky").unwrap();
        assert_eq!(changed(), ["HEAD"]);
    }
}
