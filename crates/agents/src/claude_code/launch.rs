#![deny(clippy::fn_params_excessive_bools)]

use crate::id::AgentId;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::vendor_list::Sidecar;
use rpc::{OpenError, RpcError, code};
use serde_json::{Map, Value, json};
use tokio::sync::OnceCell;
use unicode_normalization::UnicodeNormalization;

use super::extras;
use super::launch_files::{
    ConfigLock, is_symlink, landing, replace_file, replace_text, user_settings, user_settings_read,
};
use super::models::{LaunchFacts, Lean, Permission};
use super::plugins;
use super::profiles::profile;
use crate::brief::Role;
use crate::launch_files::Bin;

pub const INTENT_MISSING: &str =
    "roundup: hope's intent skill is missing; this Door runs without it.";

pub const STATE_EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

pub const INTERRUPT_EVENT: &str = "Interrupt";

const INTERRUPT_SINCE: semver::Version = semver::Version::new(2, 1, 335);

static TRUSTING: Mutex<()> = Mutex::new(());

#[cfg(any(test, feature = "test-support"))]
pub type ImportObserver = Arc<dyn Fn(&Path, &'static str, u64) + Send + Sync>;

pub(super) const SUBAGENT_CACHE_TTL: &str = "CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL";

#[derive(Clone)]
pub struct Launcher {
    pub(super) bin: String,
    claude_json: PathBuf,
    pub(super) conversation_dir: PathBuf,
    pub(super) sidecar: Option<Sidecar>,
    pub(super) listings: Arc<tokio::sync::watch::Sender<u64>>,
    #[cfg(any(test, feature = "test-support"))]
    pub import_observer: Option<ImportObserver>,
    rup: PathBuf,
    home: Option<PathBuf>,
    user_defaults: BTreeSet<&'static str>,
    lacks_intent: bool,
    door_file: Option<PathBuf>,
    door_refusal: fn(&str) -> Option<String>,
    door_accepted: Arc<Mutex<Option<String>>>,
    decide: super::DecideSlot,
    pub(crate) fork_session: bool,
    plugins: Arc<OnceCell<Delivery>>,
    pub(super) sockets: Arc<std::sync::OnceLock<tempfile::TempDir>>,
    interrupt_hook: Arc<std::sync::OnceLock<bool>>,
    pub(super) retained_inboxes: Arc<Mutex<std::collections::HashMap<String, PathBuf>>>,
    pub(super) modes: Arc<Mutex<std::collections::HashMap<String, super::models::LaunchMode>>>,
    pub(super) overviews: Arc<super::overview_cache::Reads>,
    pub(super) printed: Arc<super::printed::PrintedCache>,
    extension_skills: Arc<Mutex<Option<ExtensionSkills>>>,
    remote: Option<remote::Remote>,
    folder: Option<String>,
    read_cache: Option<PathBuf>,
}

pub type ExtensionSkills = Arc<dyn Fn() -> Vec<(String, PathBuf)> + Send + Sync>;

struct Delivery {
    data: PathBuf,
    plugins: plugins::Plugins,
    runtime: plugins::Runtime,
}

impl PartialEq for Launcher {
    fn eq(&self, other: &Self) -> bool {
        (
            &self.bin,
            &self.claude_json,
            &self.conversation_dir,
            &self.rup,
            &self.home,
            &self.user_defaults,
        ) == (
            &other.bin,
            &other.claude_json,
            &other.conversation_dir,
            &other.rup,
            &other.home,
            &other.user_defaults,
        )
    }
}
impl Eq for Launcher {}
impl std::fmt::Debug for Launcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launcher")
            .field("bin", &self.bin)
            .field("claude_json", &self.claude_json)
            .field("rup", &self.rup)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
pub struct Folders<'a> {
    pub project: &'a Path,
    pub data: &'a Path,
    pub adopted: Option<&'a Path>,
}

#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub folders: Folders<'a>,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    pub resume: Option<&'a str>,
    pub role: Role,
    pub facts: &'a LaunchFacts,
}

impl Launcher {
    #[must_use]
    pub fn decide_slot(&self) -> super::DecideSlot {
        self.decide.clone()
    }

    pub(crate) fn forking(&self) -> Self {
        Self {
            fork_session: true,
            ..self.clone()
        }
    }

    pub fn placement(&self) -> super::PlacementCall {
        super::PlacementCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
            project: None,
        }
    }

    pub fn guess(&self) -> super::GuessCall {
        super::GuessCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
            project: None,
        }
    }

    pub fn stop_judge(&self) -> super::StopCall {
        super::StopCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    pub fn links_call(&self) -> super::LinksCall {
        super::LinksCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    pub fn note_call(&self) -> super::NoteCall {
        super::NoteCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    pub fn skill_body(&self, cwd: &Path, root: &Path, name: &str) -> Option<String> {
        super::skill_body(
            self.home.as_deref().unwrap_or(Path::new("")),
            cwd,
            root,
            name,
        )
    }

    pub(super) fn one_shot_settings(&self, project: &Path) -> Result<Value, String> {
        user_settings(&self.conversation_dir, project).map_err(|err| err.to_string())
    }

    pub(crate) fn rup(&self) -> &Path {
        &self.rup
    }

    pub fn rup_dir(&self) -> Option<PathBuf> {
        self.rup
            .parent()
            .filter(|dir| dir.is_absolute())
            .map(Path::to_path_buf)
    }

    pub fn new(
        bin: impl Into<String>,
        claude_json: PathBuf,
        rup: PathBuf,
        home: Option<PathBuf>,
    ) -> Self {
        let conversation_dir = match &home {
            Some(home) if claude_json == home.join(".claude.json") => home.join(".claude"),
            _ => claude_json.parent().unwrap_or(Path::new(".")).to_path_buf(),
        };
        Self {
            conversation_dir,
            #[cfg(not(any(test, feature = "test-support")))]
            sidecar: None,
            #[cfg(any(test, feature = "test-support"))]
            sidecar: Some(Sidecar::at(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/sidecar"),
            )),
            listings: Arc::new(tokio::sync::watch::channel(0).0),
            #[cfg(any(test, feature = "test-support"))]
            import_observer: None,
            bin: bin.into(),
            claude_json,
            door_file: home.as_ref().map(|home| home.join(".roundup/door.md")),
            door_refusal: |_| None,
            door_accepted: Arc::default(),
            decide: super::DecideSlot::default(),
            rup,
            home,
            user_defaults: BTreeSet::new(),
            lacks_intent: false,
            fork_session: false,
            plugins: Arc::new(OnceCell::new()),
            sockets: Arc::new(std::sync::OnceLock::new()),
            interrupt_hook: Arc::new(std::sync::OnceLock::new()),
            retained_inboxes: Default::default(),
            modes: Arc::default(),
            overviews: Arc::default(),
            printed: Arc::default(),
            extension_skills: Arc::default(),
            remote: None,
            folder: None,
            read_cache: None,
        }
    }

    #[must_use]
    pub fn with_read_cache(mut self, dir: &Path) -> Self {
        self.read_cache = Some(dir.join("reads"));
        self
    }

    pub(crate) fn read_cache(&self) -> Option<&Path> {
        self.read_cache.as_deref()
    }

    #[must_use]
    pub fn on_machine(
        &self,
        machine: Option<&str>,
        host: Arc<impl crate::worktree::Machines + 'static>,
        folder_on: Option<&str>,
    ) -> Self {
        Self {
            remote: machine.map(|machine| remote::Remote::new(machine, host)),
            folder: folder_on.map(str::to_owned),
            ..self.clone()
        }
    }

    pub fn bind_extension_skills(&self, skills: ExtensionSkills) {
        *self
            .extension_skills
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(skills);
    }

    fn extension_skills(&self) -> Vec<(String, PathBuf)> {
        let bound = self
            .extension_skills
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut skills = bound.map_or_else(Vec::new, |skills| skills());
        skills.retain(|(_, folder)| folder.join("SKILL.md").is_file());
        skills
    }

    #[must_use]
    pub fn with_door_file(mut self, file: PathBuf) -> Self {
        self.door_file = Some(file);
        self
    }

    #[must_use]
    pub fn with_door_refusal(mut self, refusal: fn(&str) -> Option<String>) -> Self {
        self.door_refusal = refusal;
        self
    }

    #[must_use]
    pub fn without_intent_skill(mut self) -> Self {
        self.lacks_intent = true;
        self
    }

    fn door_lacks_intent(&self, role: Role, settings: &Value, project: &Path) -> bool {
        if role != Role::Door {
            return false;
        }
        if let Some(name) = enabled_plugin(settings, "hope") {
            return extras::resolve(
                &self.extras_sources(project),
                &contracts::agent::Extras {
                    plugins: vec![name.to_owned()],
                    ..Default::default()
                },
            )
            .ok()
            .is_none_or(|delivery| {
                !delivery
                    .plugins
                    .iter()
                    .any(|path| path.join("skills/intent/SKILL.md").is_file())
            });
        }
        self.lacks_intent || !plugins::has_intent()
    }

    pub(crate) const BIN: Bin = Bin {
        variable: "ROUNDUP_CLAUDE_BIN",
        name: "claude",
        product: "Claude Code",
    };

    pub fn from_env() -> Result<Self, OpenError> {
        Self::from_vars(|name| std::env::var_os(name), &std::env::current_exe()?)
    }

    pub fn from_vars(
        var: impl Fn(&str) -> Option<OsString>,
        exe: &Path,
    ) -> Result<Self, OpenError> {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        let bin = Self::BIN.named(var).to_string_lossy().into_owned();
        let home = var("HOME").map(PathBuf::from);
        let config_dir = var("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        let claude_json = match (&config_dir, &home) {
            (Some(dir), _) => dir.join(".claude.json"),
            (None, Some(home)) => home.join(".claude.json"),
            (None, None) => return Err("neither CLAUDE_CONFIG_DIR nor HOME is set".into()),
        };
        let rup = var("ROUNDUP_RUP_BIN").map_or_else(|| exe.with_file_name("rup"), PathBuf::from);
        let mut launcher = Self::new(bin, claude_json, rup, home);
        if let Some(dir) = config_dir {
            launcher.conversation_dir = dir;
        }
        launcher.user_defaults = [
            "ENABLE_TOOL_SEARCH",
            "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS",
            "CLAUDE_CODE_PLUGIN_DIR_WATCH",
            SUBAGENT_CACHE_TTL,
            plan::NO_FLICKER,
            plan::ALTERNATE_SCREEN,
            plan::CODE_MODE,
        ]
        .into_iter()
        .filter(|name| var(name).is_some())
        .collect();
        launcher.sidecar = Sidecar::beside(exe, var("ROUNDUP_SIDECAR_DIR"));
        Ok(launcher)
    }

    pub(super) fn knows_interrupt_hook(&self) -> bool {
        *self.interrupt_hook.get_or_init(|| {
            let Ok(out) = std::process::Command::new(&self.bin)
                .arg("--version")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
            else {
                return false;
            };
            String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .next()
                .and_then(|word| semver::Version::parse(word).ok())
                .is_some_and(|found| found >= INTERRUPT_SINCE)
        })
    }

    pub fn program(&self) -> Option<PathBuf> {
        std::fs::canonicalize(which::which(&self.bin).ok()?).ok()
    }

    pub async fn commands(
        &self,
        dir: &Path,
        id: &str,
        cwd: &Path,
    ) -> Result<Vec<contracts::agent::SessionCommand>, RpcError> {
        let (Some(sidecar), Some(id)) = (&self.sidecar, AgentId::parse(id)) else {
            return Ok(Vec::new());
        };
        sidecar
            .commands(
                &self.conversation_dir,
                cwd,
                &settings_path(dir, id),
                &self.bin,
            )
            .await
    }

    pub fn discard(dir: &Path, id: &str) -> std::io::Result<()> {
        let Some(id) = AgentId::parse(id) else {
            return Ok(());
        };
        for file in [
            settings_path(dir, id),
            mcp_config_path(dir, id),
            brief_path(dir, id),
            lean_path(dir, id),
            start_settings_path(dir, id),
            extra_dirs_path(dir, id),
        ] {
            match std::fs::remove_file(file) {
                Err(err) if err.kind() != ErrorKind::NotFound => return Err(err),
                _ => {}
            }
        }
        match std::fs::remove_dir_all(extras_dir(dir, id)) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        Ok(())
    }

    pub fn extras_sources<'a>(&'a self, project: &'a Path) -> extras::Sources<'a> {
        extras::Sources {
            claude_dir: &self.conversation_dir,
            claude_json: &self.claude_json,
            project,
        }
    }
}

mod parts;
mod paths;
mod plan;
mod remote;
mod seam;
mod write;

use self::paths::Paths;
pub use paths::settings_marker;
use paths::*;
pub(in crate::claude_code) use paths::{extra_dirs_path, lean_path, start_settings_path};
