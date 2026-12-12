//! The AI that writes left-off cards: the user's own Claude Code or Codex, or
//! an endpoint they set up. None of them may change a repo.

pub mod api;
pub mod cli;
pub mod prompt;

use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cards::CardText;
use crate::changes;
use crate::settings::Settings;
use cli::Cli;
use prompt::Context;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ProviderId {
    Claude,
    Codex,
    Api,
}

impl ProviderId {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Api];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Api => "The custom endpoint",
        }
    }

    /// How it is stored in the database, the same as in JSON.
    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Api => "api",
        }
    }

    fn command(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude"),
            Self::Codex => Some("codex"),
            Self::Api => None,
        }
    }
}

/// Which providers write cards. With two, the second one is only asked when the
/// first isn't installed or fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AiChoice {
    ClaudeThenCodex,
    CodexThenClaude,
    Claude,
    Codex,
    Api,
    None,
}

impl AiChoice {
    pub fn order(self) -> &'static [ProviderId] {
        use ProviderId::{Api, Claude, Codex};
        match self {
            Self::ClaudeThenCodex => &[Claude, Codex],
            Self::CodexThenClaude => &[Codex, Claude],
            Self::Claude => &[Claude],
            Self::Codex => &[Codex],
            Self::Api => &[Api],
            Self::None => &[],
        }
    }
}

#[derive(Debug)]
pub struct Failure {
    /// Ready to show to the user.
    pub message: String,
    /// What the provider said, for the log.
    pub output: String,
    /// The repo changed during the call.
    pub changed_repo: bool,
}

impl Failure {
    fn new(message: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            output: output.into(),
            changed_repo: false,
        }
    }
}

pub trait Provider {
    fn id(&self) -> ProviderId;
    /// Whether it runs inside the repo and can open files there.
    fn reads_repo(&self) -> bool;
    /// Sends one prompt and returns the answer as text.
    fn ask(&self, folder: &Path, prompt: &str) -> Result<String, Failure>;
}

/// `None` if it isn't installed or set up.
pub fn find(id: ProviderId, settings: &Settings) -> Option<Box<dyn Provider>> {
    match id {
        ProviderId::Claude => Some(Box::new(Cli::find(id, &settings.claude_model)?)),
        ProviderId::Codex => Some(Box::new(Cli::find(id, &settings.codex_model)?)),
        ProviderId::Api => {
            // Without a keychain an endpoint that needs no key still works.
            let key = api::key().unwrap_or_default();
            let api = api::Api::new(&settings.api_base_url, &settings.api_model, key)?;
            Some(Box::new(api))
        }
    }
}

/// Has a provider write the card. The providers are already set up to be
/// read-only; comparing the repo before and after is the second safety layer.
pub fn summarize(
    provider: &dyn Provider,
    repo: &Path,
    context: &Context,
) -> Result<CardText, Failure> {
    let name = provider.id().name();
    let prompt = context.prompt(provider.reads_repo());
    if !provider.reads_repo() {
        return read_answer(name, provider.ask(repo, &prompt)?);
    }
    let look = || {
        changes::snapshot(repo).map_err(|error| {
            Failure::new(
                format!("Couldn't check the repo before or after: {error}"),
                "",
            )
        })
    };
    let before = look()?;
    let answer = provider.ask(repo, &prompt);
    // Also after a failed call: it may have changed something before that.
    let changed = before.differences(&look()?);
    if !changed.is_empty() {
        let more = changed.len().saturating_sub(5);
        let mut names = changed[..changed.len() - more].join(", ");
        if more > 0 {
            names.push_str(&format!(" and {more} more"));
        }
        let mut failure = Failure::new(
            format!(
                "{} changed while {name} was reading it: {names}.",
                repo.display()
            ),
            answer.unwrap_or_else(|failure| failure.output),
        );
        failure.changed_repo = true;
        return Err(failure);
    }
    read_answer(name, answer?)
}

fn read_answer(name: &str, answer: String) -> Result<CardText, Failure> {
    prompt::extract(&answer).ok_or_else(|| {
        Failure::new(
            format!("{name} answered, but not in the format Logbook needs."),
            answer,
        )
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fake<F>(F);

    impl<F: Fn(&Path) -> Result<String, Failure>> Provider for Fake<F> {
        fn id(&self) -> ProviderId {
            ProviderId::Claude
        }
        fn reads_repo(&self) -> bool {
            true
        }
        fn ask(&self, folder: &Path, _: &str) -> Result<String, Failure> {
            (self.0)(folder)
        }
    }

    fn run(act: impl Fn(&Path) -> Result<String, Failure>) -> Result<CardText, Failure> {
        let dir = tempfile::tempdir().unwrap();
        git2::Repository::init(dir.path()).unwrap();
        let repo: PathBuf = dir.path().into();
        std::fs::write(repo.join("work.txt"), "not committed").unwrap();
        summarize(&Fake(act), &repo, &Context::default())
    }

    const ANSWER: &str = r#"{"doing": "a", "broken": "b", "next": "c"}"#;

    #[test]
    fn a_provider_that_only_reads_gives_a_card() {
        let card = run(|folder| {
            std::fs::read(folder.join("work.txt")).unwrap();
            Ok(ANSWER.into())
        });
        assert_eq!(card.unwrap().next, "c");
        assert!(!run(|_| Ok("sorry".into())).unwrap_err().changed_repo);
    }

    #[test]
    fn a_provider_that_changes_the_repo_is_caught() {
        let failure = run(|folder| {
            std::fs::write(folder.join("work.txt"), "overwritten").unwrap();
            Ok(ANSWER.into())
        })
        .unwrap_err();
        assert!(failure.changed_repo);
        assert!(failure.message.contains("work.txt"), "{}", failure.message);

        let failure = run(|folder| {
            std::fs::write(folder.join("extra.txt"), "").unwrap();
            Err(Failure::new("crashed", "its output"))
        })
        .unwrap_err();
        assert!(failure.changed_repo, "also when the call itself failed");
        assert_eq!(failure.output, "its output");
    }
}
