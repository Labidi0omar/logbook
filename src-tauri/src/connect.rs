//! Connects Claude Code and Codex, so that they report to Logbook by themselves.
//! Only happens when the user presses the button, and can be undone.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::Serialize;
use serde_json::{json, Value};
use ts_rs::TS;

use crate::ai::{cli, ProviderId};
use crate::bridge::Bridge;
use crate::error::{AppError, Result};

const SKILL: &str = include_str!("../agent-skill.md");
/// In every folder Logbook makes for an AI, so it never removes another one.
const MARK: &str = ".made-by-logbook";

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Connections {
    pub claude: AgentLink,
    pub codex: AgentLink,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AgentLink {
    /// It is installed.
    pub found: bool,
    pub connected: bool,
}

/// Where the AIs keep the user's settings.
struct Homes {
    claude: PathBuf,
    /// Shared by Codex and other agents.
    skills: PathBuf,
}

impl Homes {
    fn find() -> Result<Self> {
        let home = std::env::home_dir()
            .ok_or_else(|| AppError::InvalidInput("Your home folder wasn't found.".into()))?;
        Ok(Self {
            claude: std::env::var_os("CLAUDE_CONFIG_DIR")
                .map_or_else(|| home.join(".claude"), PathBuf::from),
            skills: home.join(".agents").join("skills"),
        })
    }

    fn plugin(&self) -> PathBuf {
        self.claude.join("skills").join("logbook")
    }

    fn codex_skill(&self) -> PathBuf {
        self.skills.join("logbook")
    }
}

/// Where Claude Code keeps its settings and sessions.
pub fn claude_folder() -> Result<PathBuf> {
    Ok(Homes::find()?.claude)
}

pub fn status() -> Result<Connections> {
    let homes = Homes::find()?;
    Ok(Connections {
        claude: AgentLink {
            // The desktop app brings its own, which isn't on the PATH.
            found: homes.claude.is_dir() || cli::installed(ProviderId::Claude).is_some(),
            connected: homes.plugin().join(MARK).exists(),
        },
        codex: AgentLink {
            found: cli::installed(ProviderId::Codex).is_some(),
            connected: homes.codex_skill().join(MARK).exists(),
        },
    })
}

pub fn connect(bridge: &Bridge, agent: ProviderId) -> Result<()> {
    let homes = Homes::find()?;
    install_program(bridge)?;
    match agent {
        ProviderId::Claude => write_plugin(&homes.plugin(), bridge),
        ProviderId::Codex => {
            let skill = homes.codex_skill();
            own(&skill)?;
            // Adding it twice is an error.
            let _ = cli::call(agent, &["mcp", "remove", "logbook"]);
            let program = bridge.program().display().to_string();
            let folder = bridge.folder().display().to_string();
            cli::call(
                agent,
                &[
                    "mcp", "add", "logbook", "--", &program, "agent", &folder, "mcp",
                ],
            )?;
            write_files(&skill, bridge, &[("SKILL.md", SKILL.to_owned())])
        }
        ProviderId::Api => Err(AppError::InvalidInput(
            "A custom endpoint can't use Logbook's tool.".into(),
        )),
    }
}

pub fn disconnect(agent: ProviderId) -> Result<()> {
    let homes = Homes::find()?;
    match agent {
        ProviderId::Claude => remove(&homes.plugin()),
        ProviderId::Codex => {
            cli::call(agent, &["mcp", "remove", "logbook"])?;
            remove(&homes.codex_skill())
        }
        ProviderId::Api => Ok(()),
    }
}

/// After an update of Logbook, the AIs get the new version too.
pub fn refresh(bridge: &Bridge) -> Result<()> {
    let homes = Homes::find()?;
    let plugin = homes.plugin();
    let is_ours = |folder: &Path| {
        // A Logbook with another data folder (in development) isn't this one.
        fs::read_to_string(folder.join(MARK))
            .is_ok_and(|mark| mark == bridge.folder().display().to_string())
    };
    let (claude, codex) = (is_ours(&plugin), is_ours(&homes.codex_skill()));
    if claude || codex {
        install_program(bridge)?;
    }
    if claude {
        write_plugin(&plugin, bridge)?;
    }
    if codex {
        fs::write(homes.codex_skill().join("SKILL.md"), SKILL)?;
    }
    Ok(())
}

/// Claude Code loads a folder like this by itself, as a plugin: a tool, a skill
/// and two hooks.
fn write_plugin(folder: &Path, bridge: &Bridge) -> Result<()> {
    let program = bridge.program().display().to_string();
    let agent = |what: &str| json!(["agent", bridge.folder().display().to_string(), what]);
    let hook = |what: &str| {
        json!([{"hooks": [{
            "type": "command", "command": program, "args": agent(what), "timeout": 20
        }]}])
    };
    let plugin = json!({
        "name": "logbook",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Writes what was done in each session to Logbook.",
    });
    let mcp = json!({"mcpServers": {"logbook": {"command": program, "args": agent("mcp")}}});
    let hooks = json!({
        "description": "Reminds the AI to report its work to Logbook.",
        "hooks": {"SessionStart": hook("start"), "Stop": hook("stop")},
    });
    write_files(
        folder,
        bridge,
        &[
            (".claude-plugin/plugin.json", pretty(&plugin)?),
            (".mcp.json", pretty(&mcp)?),
            ("hooks/hooks.json", pretty(&hooks)?),
            ("skills/logbook/SKILL.md", SKILL.to_owned()),
        ],
    )
}

fn pretty(value: &Value) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

/// Refuses a folder that someone else made.
fn own(folder: &Path) -> Result<()> {
    if folder.exists() && !folder.join(MARK).exists() {
        return Err(AppError::InvalidInput(format!(
            "There already is another “logbook” in {}. Rename it first.",
            folder.display()
        )));
    }
    Ok(())
}

fn write_files(folder: &Path, bridge: &Bridge, files: &[(&str, String)]) -> Result<()> {
    own(folder)?;
    fs::create_dir_all(folder)?;
    // First, so that a half-written folder can still be repaired or removed.
    fs::write(folder.join(MARK), bridge.folder().display().to_string())?;
    for (name, content) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    Ok(())
}

fn remove(folder: &Path) -> Result<()> {
    if folder.join(MARK).exists() {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

/// AIs get their own copy of the program. A running one can't be replaced on
/// Windows, and theirs runs for as long as a session is open, so updating
/// Logbook would fail otherwise.
fn install_program(bridge: &Bridge) -> Result<()> {
    let ours = std::env::current_exe()?;
    let copy = bridge.program();
    let folder = copy.parent().unwrap_or(bridge.folder());
    fs::create_dir_all(folder)?;
    for entry in fs::read_dir(folder)?.flatten() {
        // Fails while it still runs. The next start tries again.
        if entry.file_name().to_string_lossy().starts_with("old-") {
            let _ = fs::remove_file(entry.path());
        }
    }
    if copy.exists() {
        if fs::read(&copy)? == fs::read(&ours)? {
            return Ok(());
        }
        // A running program can be renamed.
        let time = Local::now().format("%Y%m%d%H%M%S");
        fs::rename(&copy, folder.join(format!("old-{time}")))?;
    }
    fs::copy(ours, copy)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_is_complete_and_goes_away_again() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("the bridge"));
        let folder = dir.path().join("skills").join("logbook");
        for _ in 0..2 {
            write_plugin(&folder, &bridge).unwrap();
        }
        let read = |name: &str| -> Value {
            serde_json::from_slice(&fs::read(folder.join(name)).unwrap()).unwrap()
        };
        let stop = &read("hooks/hooks.json")["hooks"]["Stop"][0]["hooks"][0];
        assert_eq!(stop["command"], bridge.program().display().to_string());
        assert_eq!(stop["args"][0], crate::config::AGENT_ARG);
        assert_eq!(stop["args"][2], "stop");
        assert_eq!(read(".mcp.json")["mcpServers"]["logbook"]["args"][2], "mcp");
        assert!(SKILL.starts_with("---\nname: logbook\ndescription: "));
        remove(&folder).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn a_folder_someone_else_made_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("logbook");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("SKILL.md"), "mine").unwrap();
        assert!(write_plugin(&folder, &Bridge::new(dir.path().into())).is_err());
        remove(&folder).unwrap();
        assert_eq!(fs::read_to_string(folder.join("SKILL.md")).unwrap(), "mine");
    }
}
