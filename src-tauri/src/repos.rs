//! The state of every linked repo, for the Git page: what isn't committed, what
//! exists only on this computer, and its branches, stashes and tags. Like
//! `git.rs`, this never writes to a repo, and it never goes online either: what
//! is pushed is what git knew after the last push or fetch.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use git2::{BranchType, Oid, Repository, Sort, Status, StatusOptions};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ai::ProviderId;
use crate::error::{AppError, Result};
use crate::settings::Settings;
use crate::{changes, config, stuck};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Repos {
    pub repos: Vec<RepoState>,
    /// Who can be asked to commit or push. Null if nobody is installed.
    pub agent: Option<ProviderId>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct RepoState {
    pub id: i32,
    pub project_id: i32,
    pub name: String,
    pub path: String,
    /// Null if it can't be read, and `problem` says why.
    pub state: Option<GitState>,
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct GitState {
    /// Null if a commit is checked out instead of a branch.
    pub branch: Option<String>,
    /// On all local branches, by anybody.
    pub commits: u32,
    #[ts(type = "number | null")]
    pub last_commit_at: Option<i64>,
    /// It has a remote that isn't a folder.
    pub online: bool,
    /// Where its page is, if there is one to open in the browser.
    pub host: Option<String>,
    /// Commits that aren't on any online remote.
    pub local_only: u32,
    /// Commits on the remote that the current branch doesn't have.
    pub behind: u32,
    /// The latest change comes first. Cut off, unlike `uncommitted`.
    pub files: Vec<UncommittedFile>,
    pub uncommitted: u32,
    /// The current one first, then the latest.
    pub branches: Vec<BranchState>,
    /// Newest first.
    pub stashes: Vec<Mark>,
    /// Newest first.
    pub tags: Vec<Mark>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct UncommittedFile {
    /// Ends in `/` for a folder that is new as a whole.
    pub path: String,
    pub change: FileState,
    /// When the file was last saved. Null if it is deleted.
    #[ts(type = "number | null")]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FileState {
    New,
    Changed,
    Deleted,
    Conflict,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct BranchState {
    pub name: String,
    pub current: bool,
    #[ts(type = "number")]
    pub at: i64,
    /// The title of its last commit.
    pub title: String,
    pub local_only: u32,
    /// The main branch, if it has everything from this one.
    pub merged_into: Option<String>,
    /// Nothing happened on it for a while, and its work isn't on the main branch.
    pub forgotten: bool,
}

/// A stash or a tag.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Mark {
    pub name: String,
    #[ts(type = "number")]
    pub at: i64,
}

struct Linked {
    id: i32,
    project_id: i32,
    path: PathBuf,
}

/// What to read. It is apart from the reading, which takes a moment and
/// shouldn't hold the database meanwhile.
pub struct Request {
    repos: Vec<Linked>,
    settings: Settings,
}

pub fn request(connection: &Connection) -> Result<Request> {
    let repos = connection
        .prepare_cached("SELECT id, project_id, path FROM repos")?
        .query_map([], |row| {
            Ok(Linked {
                id: row.get(0)?,
                project_id: row.get(1)?,
                path: PathBuf::from(row.get::<_, String>(2)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Request {
        repos,
        settings: Settings::load(connection)?,
    })
}

impl Request {
    /// The repo with the latest commit comes first.
    pub fn read(&self, now: i64) -> Result<Repos> {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let share = self.repos.len().div_ceil(threads).max(1);
        let mut repos = std::thread::scope(|scope| -> Result<Vec<RepoState>> {
            let workers: Vec<_> = self
                .repos
                .chunks(share)
                .map(|share| {
                    scope.spawn(move || -> Vec<RepoState> {
                        share.iter().map(|repo| read_one(repo, now)).collect()
                    })
                })
                .collect();
            let mut repos = Vec::new();
            for worker in workers {
                repos.extend(worker.join().map_err(|_| AppError::ScanStopped)?);
            }
            Ok(repos)
        })?;
        repos.sort_by_key(|repo| {
            let last = repo.state.as_ref().and_then(|state| state.last_commit_at);
            (std::cmp::Reverse(last), repo.id)
        });
        Ok(Repos {
            repos,
            agent: stuck::agents(&self.settings).first().copied(),
        })
    }
}

fn read_one(repo: &Linked, now: i64) -> RepoState {
    let (state, problem) = match state(&repo.path, now) {
        Ok(state) => (Some(state), None),
        Err(_) if !repo.path.is_dir() => {
            let problem = format!("The repo isn't at {} anymore.", repo.path.display());
            (None, Some(problem))
        }
        Err(error) => (None, Some(error.to_string())),
    };
    let name = repo.path.file_name();
    RepoState {
        id: repo.id,
        project_id: repo.project_id,
        name: name.map_or_else(
            || repo.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        path: repo.path.display().to_string(),
        state,
        problem,
    }
}

fn state(path: &Path, now: i64) -> Result<GitState> {
    let mut repo = Repository::open(path)?;
    let stashes = stashes(&mut repo)?;
    let online = online_remotes(&repo)?;
    let branches = branches(&repo, &online, now)?;
    let mut tips = Vec::new();
    for branch in repo.branches(Some(BranchType::Local))? {
        tips.extend(branch?.0.get().target());
    }
    // Commits can also be made without a branch.
    let head = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    tips.extend(head.as_ref().map(git2::Commit::id));
    let files = files(&repo)?;
    let last_branch = branches.iter().map(|branch| branch.at).max();
    Ok(GitState {
        branch: current_branch(&repo),
        commits: count(&repo, &tips, &[])?,
        last_commit_at: last_branch.max(head.map(|commit| commit.time().seconds())),
        online: !online.is_empty(),
        host: page(&repo)?.map(|(host, _)| host),
        local_only: count(&repo, &tips, &online)?,
        behind: behind(&repo),
        uncommitted: to_u32(files.len()),
        files: files.into_iter().take(config::GIT_FILES_SHOWN).collect(),
        branches,
        stashes,
        tags: tags(&repo)?,
    })
}

fn to_u32(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// Also the name of a branch that has no commit yet.
fn current_branch(repo: &Repository) -> Option<String> {
    let head = repo.find_reference("HEAD").ok()?;
    let target = head.symbolic_target().ok().flatten()?;
    target.strip_prefix("refs/heads/").map(String::from)
}

/// The commits these tips have and the online remotes don't.
fn count(repo: &Repository, tips: &[Oid], online: &[String]) -> Result<u32> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::NONE)?;
    for tip in tips {
        walk.push(*tip)?;
    }
    for remote in online {
        walk.hide_glob(&format!("refs/remotes/{remote}/*"))?;
    }
    let mut commits = 0;
    for id in walk {
        id?;
        commits += 1;
    }
    Ok(commits)
}

fn behind(repo: &Repository) -> u32 {
    let find = || {
        let head = git2::Branch::wrap(repo.head()?);
        let theirs = head.upstream()?.get().peel_to_commit()?.id();
        let ours = head.get().peel_to_commit()?.id();
        repo.graph_ahead_behind(ours, theirs)
    };
    // It fails for a branch that was never pushed.
    find().map_or(0, |(_, behind)| to_u32(behind))
}

/// Every remote with its address. `origin` comes first.
fn remotes(repo: &Repository) -> Result<Vec<(String, String)>> {
    let mut found = Vec::new();
    for name in repo.remotes()?.iter_bytes() {
        let name = String::from_utf8_lossy(name).into_owned();
        if let Ok(remote) = repo.find_remote(&name) {
            let url = String::from_utf8_lossy(remote.url_bytes()).into_owned();
            found.push((name, url));
        }
    }
    found.sort_by_key(|(name, _)| name != "origin");
    Ok(found)
}

fn online_remotes(repo: &Repository) -> Result<Vec<String>> {
    let remotes = remotes(repo)?.into_iter();
    Ok(remotes
        .filter(|(_, url)| is_online(url))
        .map(|(name, _)| name)
        .collect())
}

/// A remote can also be a folder, maybe on the same disk.
fn is_online(url: &str) -> bool {
    match url.split_once("://") {
        Some((scheme, _)) => !scheme.eq_ignore_ascii_case("file"),
        // `git@host:path`, but not `C:\folder` or `./a:b`.
        None => url
            .split_once(':')
            .is_some_and(|(host, _)| host.len() > 1 && !host.contains(['/', '\\'])),
    }
}

/// The host, and the address of the repo's page there.
fn page(repo: &Repository) -> Result<Option<(String, String)>> {
    Ok(remotes(repo)?.iter().find_map(|(_, url)| web_address(url)))
}

/// A remote's address can hold a password, so only host and path are taken.
fn web_address(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://").unwrap_or(("scp", url));
    let (place, path) = match scheme {
        "scp" => rest.split_once(':')?,
        "http" | "https" | "ssh" | "git+ssh" => rest.split_once('/')?,
        _ => return None,
    };
    let place = place.rsplit_once('@').map_or(place, |(_, host)| host);
    let host = place.split_once(':').map_or(place, |(host, _)| host);
    // The port of SSH says nothing about the website.
    let shown = if scheme.starts_with("http") {
        place
    } else {
        host
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let plain = |text: &str, more: &str| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || more.contains(c);
        !text.is_empty() && text.chars().all(allowed)
    };
    // Any server can be reached with SSH, also one without a website.
    let has_website = scheme.starts_with("http") || config::GIT_WEBSITES.contains(&host);
    let valid = has_website && plain(shown, ".-:") && plain(path, "/._-~");
    let web = if scheme == "http" { "http" } else { "https" };
    valid.then(|| (host.to_lowercase(), format!("{web}://{shown}/{path}")))
}

fn files(repo: &Repository) -> Result<Vec<UncommittedFile>> {
    let Some(folder) = repo.workdir() else {
        return Ok(Vec::new());
    };
    let mut options = StatusOptions::new();
    options.include_untracked(true).exclude_submodules(true);
    let mut files: Vec<UncommittedFile> = repo
        .statuses(Some(&mut options))?
        .iter()
        .map(|entry| {
            let path = String::from_utf8_lossy(entry.path_bytes()).into_owned();
            let status = entry.status();
            let file = std::fs::symlink_metadata(folder.join(&path)).ok();
            let saved = file.and_then(|file| file.modified().ok());
            let saved = saved.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            let change = if status.is_conflicted() {
                FileState::Conflict
            } else if status.intersects(Status::WT_DELETED | Status::INDEX_DELETED) {
                FileState::Deleted
            } else if status.intersects(Status::WT_NEW | Status::INDEX_NEW) {
                FileState::New
            } else {
                FileState::Changed
            };
            UncommittedFile {
                path,
                change,
                at: saved.and_then(|time| i64::try_from(time.as_secs()).ok()),
            }
        })
        .collect();
    files.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    Ok(files)
}

fn branches(repo: &Repository, online: &[String], now: i64) -> Result<Vec<BranchState>> {
    let current = current_branch(repo);
    let mut found = Vec::new();
    for branch in repo.branches(Some(BranchType::Local))? {
        let (branch, _) = branch?;
        let name = String::from_utf8_lossy(branch.name_bytes()?).into_owned();
        found.push((name, branch.get().peel_to_commit()?));
    }
    let main = ["main", "master"]
        .into_iter()
        .find_map(|name| found.iter().find(|(known, _)| known == name))
        .or_else(|| {
            found
                .iter()
                .find(|(name, _)| Some(name) == current.as_ref())
        })
        .map(|(name, commit)| (name.clone(), commit.id()));

    let mut branches = Vec::new();
    for (name, commit) in found {
        let is_current = Some(&name) == current.as_ref();
        // A branch that was just made is where the main one is.
        let other = main
            .as_ref()
            .filter(|(main, tip)| *main != name && *tip != commit.id());
        let merged_into =
            other.filter(|(_, tip)| repo.graph_descendant_of(*tip, commit.id()).unwrap_or(false));
        let at = commit.time().seconds();
        let is_quiet = now - at > config::BRANCH_FORGOTTEN_SECONDS;
        branches.push(BranchState {
            forgotten: other.is_some() && merged_into.is_none() && !is_current && is_quiet,
            merged_into: merged_into.map(|(main, _)| main.clone()),
            local_only: count(repo, &[commit.id()], online)?,
            title: first_line(commit.message_bytes()),
            current: is_current,
            at,
            name,
        });
    }
    branches.sort_by_key(|branch| (!branch.current, std::cmp::Reverse(branch.at)));
    Ok(branches)
}

fn first_line(message: &[u8]) -> String {
    let message = String::from_utf8_lossy(message);
    message.trim().lines().next().unwrap_or_default().to_owned()
}

fn stashes(repo: &mut Repository) -> Result<Vec<Mark>> {
    let mut found = Vec::new();
    repo.stash_foreach(|_, name, id| {
        found.push((name.to_owned(), *id));
        true
    })?;
    let mut stashes = Vec::new();
    for (name, id) in found {
        let at = repo.find_commit(id)?.time().seconds();
        stashes.push(Mark { name, at });
    }
    Ok(stashes)
}

fn tags(repo: &Repository) -> Result<Vec<Mark>> {
    let mut tags = Vec::new();
    for reference in repo.references_glob("refs/tags/*")? {
        let reference = reference?;
        // A tag can also be on a file.
        if let Ok(commit) = reference.peel_to_commit() {
            tags.push(Mark {
                name: String::from_utf8_lossy(reference.shorthand_bytes()).into_owned(),
                at: commit.time().seconds(),
            });
        }
    }
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.at));
    tags.truncate(config::GIT_TAGS_SHOWN);
    Ok(tags)
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct CommitDetails {
    /// What the message says after the title.
    pub text: String,
    /// Most changed first.
    pub files: Vec<CommittedFile>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct CommittedFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// The repo a commit is in, and its message.
pub fn find_commit(connection: &Connection, hash: &str) -> Result<(PathBuf, String)> {
    connection
        .query_row(
            "SELECT path, message FROM commits JOIN repos ON repos.id = repo_id WHERE hash = ?1",
            [hash],
            |row| Ok((PathBuf::from(row.get::<_, String>(0)?), row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::InvalidInput("That commit doesn't exist anymore.".into()))
}

pub fn commit_details(path: &Path, hash: &str, message: &str) -> Result<CommitDetails> {
    let files = changes::committed(path, &[hash.to_owned()])?.files;
    let text = message.split_once('\n').map_or("", |(_, text)| text.trim());
    Ok(CommitDetails {
        text: text.to_owned(),
        files: files
            .into_iter()
            .map(|file| CommittedFile {
                path: file.path,
                added: to_u32(file.added),
                removed: to_u32(file.removed),
            })
            .collect(),
    })
}

/// The folder of a linked repo, if it is still there.
pub fn folder(connection: &Connection, repo_id: i64) -> Result<PathBuf> {
    let path: String = connection
        .query_row("SELECT path FROM repos WHERE id = ?1", [repo_id], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or_else(|| AppError::InvalidInput("That repo isn't linked anymore.".into()))?;
    if !Path::new(&path).is_dir() {
        return Err(AppError::InvalidInput(format!(
            "The repo isn't at {path} anymore."
        )));
    }
    Ok(path.into())
}

pub fn page_address(path: &Path) -> Result<String> {
    page(&Repository::open(path)?)?
        .map(|(_, address)| address)
        .ok_or_else(|| AppError::InvalidInput("This repo has no page online.".into()))
}

/// What the user can ask their agent to do in a repo.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum GitTask {
    Commit,
    Push,
    Publish,
}

impl GitTask {
    /// It goes through a command line or a link, where quotes and signs like `&` could
    /// get lost.
    pub fn prompt(self, github: Option<&str>) -> String {
        let mut prompt = self.request().to_owned();
        if let (Some(login), Self::Push | Self::Publish) = (github, self) {
            prompt.push_str(&format!(
                " My GitHub account is {login}. Check that this computer uses that account for \
                 it, and tell me first if it uses another one."
            ));
        }
        prompt
    }

    fn request(self) -> &'static str {
        match self {
            Self::Commit => {
                "Help me commit the changes in this repo. Look at git status and the diff first. \
                 Tell me in plain words what changed, and warn me about passwords, keys, large \
                 files and generated files that should not be committed. Suggest one or more \
                 commits with clear messages. Wait for my OK before you commit. Do not push."
            }
            Self::Push => {
                "Help me push this repo. Show me which commits are not pushed yet and where they \
                 would go. Check them for passwords and keys. Wait for my OK before you push, and \
                 never force push."
            }
            Self::Publish => {
                "Help me put this repo on GitHub, so that it is not only on this computer. First \
                 check the files and the whole history for passwords, keys and private data, and \
                 tell me what you find. Then ask me for the name, and whether it should be \
                 private or public. Suggest private. Wait for my OK before you create or push \
                 anything. If the GitHub command line tool gh is missing or not signed in, tell \
                 me step by step what to do."
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use git2::{Signature, Time};

    const NOW: i64 = 1_767_603_600;
    const DAY: i64 = 24 * 60 * 60;

    struct Fixture {
        dir: tempfile::TempDir,
        repo: Repository,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut options = git2::RepositoryInitOptions::new();
            let repo = Repository::init_opts(dir.path(), options.initial_head("main")).unwrap();
            Self { dir, repo }
        }

        /// An empty commit on top of `from`.
        fn commit(&self, branch: &str, from: Option<Oid>, title: &str, at: i64) -> Oid {
            let who = Signature::new("Someone", "me@example.com", &Time::new(at, 0)).unwrap();
            let empty = self.repo.treebuilder(None).unwrap().write().unwrap();
            let tree = self.repo.find_tree(empty).unwrap();
            let parent = from.map(|id| self.repo.find_commit(id).unwrap());
            let parents: Vec<_> = parent.iter().collect();
            let id = self
                .repo
                .commit(None, &who, &who, title, &tree, &parents)
                .unwrap();
            self.point(&format!("refs/heads/{branch}"), id);
            id
        }

        fn point(&self, reference: &str, to: Oid) {
            self.repo.reference(reference, to, true, "test").unwrap();
        }

        fn state(&self) -> GitState {
            state(self.dir.path(), NOW).unwrap()
        }
    }

    #[test]
    fn a_new_repo_is_empty() {
        let state = Fixture::new().state();
        assert_eq!(state.branch.as_deref(), Some("main"));
        assert_eq!((state.commits, state.uncommitted), (0, 0));
        assert_eq!(state.last_commit_at, None);
        assert!(!state.online);
    }

    #[test]
    fn only_an_online_remote_makes_commits_safe() {
        let f = Fixture::new();
        let first = f.commit("main", None, "first", NOW - 2 * DAY);
        f.commit("main", Some(first), "second", NOW - DAY);
        f.repo.remote("disk", "C:\\backup\\it").unwrap();
        f.point("refs/remotes/disk/main", first);
        let state = f.state();
        assert_eq!((state.commits, state.local_only), (2, 2));
        assert!(!state.online);

        let url = "https://token@github.com/someone/it.git";
        f.repo.remote("origin", url).unwrap();
        assert_eq!(f.state().local_only, 2, "nothing is pushed yet");
        f.point("refs/remotes/origin/main", first);
        let state = f.state();
        assert!(state.online);
        assert_eq!(state.local_only, 1);
        assert_eq!(state.host.as_deref(), Some("github.com"));
        assert_eq!(state.last_commit_at, Some(NOW - DAY));
        let address = page_address(f.dir.path()).unwrap();
        assert_eq!(address, "https://github.com/someone/it");
    }

    #[test]
    fn commits_to_pull_are_counted() {
        let f = Fixture::new();
        let first = f.commit("main", None, "first", NOW - 2 * DAY);
        let theirs = f.commit("other", Some(first), "theirs", NOW - DAY);
        f.repo.remote("origin", "git@github.com:a/b.git").unwrap();
        f.point("refs/remotes/origin/main", theirs);
        assert_eq!(f.state().behind, 0);
        let mut main = f.repo.find_branch("main", BranchType::Local).unwrap();
        main.set_upstream(Some("origin/main")).unwrap();
        assert_eq!(f.state().behind, 1);
    }

    #[test]
    fn branches_say_if_they_are_still_needed() {
        let f = Fixture::new();
        let first = f.commit("main", None, "first", NOW - 90 * DAY);
        let merged = f.commit("merged", Some(first), "merged work", NOW - 80 * DAY);
        f.commit("main", Some(merged), "latest", NOW - DAY);
        f.commit("old", Some(first), "old work", NOW - 60 * DAY);
        f.commit("fresh", Some(first), "fresh work", NOW - 2 * DAY);
        let found: Vec<_> = f
            .state()
            .branches
            .into_iter()
            .map(|b| (b.name, b.merged_into, b.forgotten))
            .collect();
        let expected = [
            ("main".to_owned(), None, false),
            ("fresh".to_owned(), None, false),
            ("old".to_owned(), None, true),
            ("merged".to_owned(), Some("main".to_owned()), false),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn files_stashes_and_tags_are_found() {
        let mut f = Fixture::new();
        let file = |name: &str| f.dir.path().join(name);
        std::fs::write(file("a.txt"), "a").unwrap();
        std::fs::write(file("b.txt"), "b").unwrap();
        let who = Signature::new("Someone", "me@example.com", &Time::new(NOW, 0)).unwrap();
        {
            let mut index = f.repo.index().unwrap();
            let all = git2::IndexAddOption::DEFAULT;
            index.add_all(["."], all, None).unwrap();
            index.write().unwrap();
            let tree = f.repo.find_tree(index.write_tree().unwrap()).unwrap();
            let id = f
                .repo
                .commit(Some("HEAD"), &who, &who, "first", &tree, &[])
                .unwrap();
            let commit = f.repo.find_object(id, None).unwrap();
            f.repo.tag_lightweight("v1", &commit, false).unwrap();
        }
        std::fs::write(file("a.txt"), "changed").unwrap();
        f.repo.stash_save(&who, "try this later", None).unwrap();

        std::fs::write(file("a.txt"), "changed again").unwrap();
        std::fs::remove_file(file("b.txt")).unwrap();
        std::fs::create_dir(file("new")).unwrap();
        std::fs::write(file("new").join("c.txt"), "c").unwrap();
        let state = f.state();
        let mut files: Vec<_> = state
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.change, file.at.is_some()))
            .collect();
        files.sort_by_key(|(path, ..)| *path);
        let expected = [
            ("a.txt", FileState::Changed, true),
            ("b.txt", FileState::Deleted, false),
            ("new/", FileState::New, true),
        ];
        assert_eq!(files, expected);
        assert_eq!(state.uncommitted, 3);
        assert_eq!(state.stashes.len(), 1);
        assert!(state.stashes[0].name.contains("try this later"));
        assert_eq!(state.tags[0].name, "v1");
    }

    #[test]
    fn web_addresses_hold_no_secrets() {
        let address = |url| web_address(url).map(|(_, address)| address);
        let github = Some("https://github.com/a/b".to_owned());
        assert_eq!(address("https://user:secret@github.com/a/b.git"), github);
        assert_eq!(address("git@github.com:a/b.git"), github);
        assert_eq!(address("ssh://git@github.com:22/a/b/"), github);
        let own_server = "http://git.example.com:3000/a/b";
        assert_eq!(address(own_server).as_deref(), Some(own_server));
        for url in [
            "C:\\code\\b",
            "../b",
            "file:///c/b",
            "git@work:a/b",
            "me@192.0.2.1:code/b.git",
            "ssh://me@example.com/code/b.git",
            "https://github.com/a/b?x=1",
            "https://github.com/a b",
            "ext::sh -c x",
        ] {
            assert_eq!(address(url), None, "{url}");
        }
        assert!(is_online("git@work:a/b"));
        assert!(!is_online("C:/code/b"));
        assert!(!is_online("file:///c/b"));
    }

    #[test]
    fn prompts_survive_a_command_line_and_ask_first() {
        let risky = [
            '"', '\'', '&', '%', '<', '>', '|', '^', '!', ';', '$', '`', '\n',
        ];
        for task in [GitTask::Commit, GitTask::Push, GitTask::Publish] {
            for github in [None, Some("some-one")] {
                assert!(!task.prompt(github).contains(risky));
                assert!(task.prompt(github).contains("Wait for my OK"));
            }
        }
        let push = GitTask::Push;
        assert!(push
            .prompt(Some("some-one"))
            .contains("account is some-one"));
        assert!(!push.prompt(None).contains("account"));
    }
}
