//! What an Agent's Claude Code is started with: a per-Agent settings file whose command hook is
//! `rup signal <agent-id>`, a per-Agent MCP config that runs `rup mcp <agent-id>`, and a pre-trusted
//! working directory (no hook fires for the trust dialog).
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

/// LC14: the one line a Door shows when its bundle lacks the `intent` skill.
pub const INTENT_MISSING: &str =
    "roundup: hope's intent skill is missing; this Door runs without it.";

/// The hook events that carry state. Notification and SubagentStop are left out on purpose: the
/// first arrives about 6 s late, the second fires spuriously (ADR 0006). H15's replay rule would
/// also drop an event here when removing its Signal from every fixture in
/// `spikes/hooks-state/log*.jsonl` and from D2, replayed with the fixture's titles alongside what
/// is left, leaves every Status unchanged; `crates/agents/tests/state_events.rs` checks the rule
/// against this list itself and finds no event prunable, since A2's star hold reads `PreToolUse`
/// to tell a star that may precede a dialog from one that may not (`mod.rs`). H15's saving is a
/// current-thread tokio runtime for `rup signal` alone (`crates/rup/src/main.rs`).
/// It is `pub` only so `crates/agents/tests/state_events.rs` can read it.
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

/// One thread at a time takes Claude's config lock: two that both found it stale would each
/// break it, and the second break would remove the lock the first had just taken.
static TRUSTING: Mutex<()> = Mutex::new(());

#[cfg(any(test, feature = "test-support"))]
pub type ImportObserver = Arc<dyn Fn(&Path, &'static str, u64) + Send + Sync>;

/// CC3: the Subagent prompt cache lifetime a child starts with when no source sets it.
pub(super) const SUBAGENT_CACHE_TTL: &str = "CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL";

#[derive(Clone)]
pub struct Launcher {
    pub(super) bin: String,
    /// Claude Code's own config file, where it remembers which folders are trusted.
    claude_json: PathBuf,
    pub(super) conversation_dir: PathBuf,
    /// U3523f: the bundled Node sidecar Import lists through.
    pub(super) sidecar: Option<Sidecar>,
    /// Counts started listings; a newer one supersedes the one running (U3523a).
    pub(super) listings: Arc<tokio::sync::watch::Sender<u64>>,
    /// Filesystem observer for isolated import tests; absent from production builds.
    #[cfg(any(test, feature = "test-support"))]
    pub import_observer: Option<ImportObserver>,
    /// The `rup` the hooks run, by absolute path: a hook's PATH is not ours to trust.
    rup: PathBuf,
    /// The user's home folder, never trusted: Claude never saves trust for it, and a saved one
    /// would trust every non-git folder below it.
    home: Option<PathBuf>,
    /// User shell values take precedence over roundup defaults.
    user_defaults: BTreeSet<&'static str>,
    /// LC14: true only for a Launcher made `without_intent_skill`; the bundle is read at a Door's start.
    lacks_intent: bool,
    /// MC43: the user's `door.md`, read at each Door launch and added after roundup's Brief.
    door_file: Option<PathBuf>,
    /// MC49: names the cause when the Config refuses a `door.md` text; none by default.
    door_refusal: fn(&str) -> Option<String>,
    /// MC49: the last accepted `door.md` text, in memory only, shared by every clone.
    door_accepted: Arc<Mutex<Option<String>>>,
    decide: super::DecideSlot,
    pub(crate) fork_session: bool,
    plugins: Arc<OnceCell<Delivery>>,
    /// B50: the private folder each Agent's messaging socket is made in, made at the first
    /// launch; gone with the Launcher.
    pub(super) sockets: Arc<std::sync::OnceLock<tempfile::TempDir>>,
    pub(super) retained_inboxes: Arc<Mutex<std::collections::HashMap<String, PathBuf>>>,
    /// B2706: the permission mode each Agent's latest normal Attempt runs in, for its notes.
    pub(super) modes: Arc<Mutex<std::collections::HashMap<String, super::models::LaunchMode>>>,
    /// RO1: what each saved conversation's overview was read to, shared by every clone.
    pub(super) overviews: Arc<super::overview_cache::Reads>,
    /// RWM1c: what each conversation record's last printed-commands read found.
    pub(super) printed: Arc<super::printed::PrintedCache>,
    /// HU72: where the Daemon binds the skills of the Extensions that are on, shared by every clone.
    extension_skills: Arc<Mutex<Option<ExtensionSkills>>>,
    /// MC78: the Machine this Launcher launches on; `None` is this Mac.
    remote: Option<remote::Remote>,
    folder: Option<String>,
    read_cache: Option<PathBuf>,
}

/// HU72: `(name, folder)` of each skill of an Extension that is on, named `<extension>:<skill>`.
pub type ExtensionSkills = Arc<dyn Fn() -> Vec<(String, PathBuf)> + Send + Sync>;

struct Delivery {
    data: PathBuf,
    plugins: plugins::Plugins,
    runtime: plugins::Runtime,
}

// Equality describes launch configuration, independent of the cached runtime probe.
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

/// The Project folder, which bounds the trusted working directory, and the Project's data folder
/// (N1), where the launch files go.
#[derive(Clone, Copy)]
pub struct Folders<'a> {
    pub project: &'a Path,
    pub data: &'a Path,
    /// The Worktree this launch runs in (G10: the user's adopted one; WL8772a: a new one lives under the data folder), which may sit outside `project`.
    pub adopted: Option<&'a Path>,
}

/// One launch of an Agent: where it runs, which conversation it continues and how it is set.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub folders: Folders<'a>,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    /// A22: the saved conversation to continue; `None` starts fresh.
    pub resume: Option<&'a str>,
    pub role: Role,
    pub facts: &'a LaunchFacts,
}

impl Launcher {
    #[must_use]
    pub fn decide_slot(&self) -> super::DecideSlot {
        self.decide.clone()
    }

    /// U7191i: this Launcher for one launch that continues its conversation as a new session.
    pub(crate) fn forking(&self) -> Self {
        Self {
            fork_session: true,
            ..self.clone()
        }
    }

    /// A39 uses the same binary as every launch, through its own Placement seam.
    pub fn placement(&self) -> super::PlacementCall {
        super::PlacementCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
            project: None,
        }
    }

    /// A8048: the next-Ask guess uses the same binary, through its own one-shot seam.
    pub fn guess(&self) -> super::GuessCall {
        super::GuessCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
            project: None,
        }
    }

    /// The user's settings a one-shot call (Placement, the stop judge) keeps.
    /// A7180b: the stop judge uses the same binary, through its own one-shot seam.
    pub fn stop_judge(&self) -> super::StopCall {
        super::StopCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    /// LH2: the links side call, through the same one-shot seam.
    pub fn links_call(&self) -> super::LinksCall {
        super::LinksCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    /// PU6: the call that writes a pickup note from a saved conversation.
    pub fn note_call(&self) -> super::NoteCall {
        super::NoteCall {
            launcher: self.clone(),
            decider: super::Decider::slotted(self.decide.clone()),
        }
    }

    /// RS2: the body of the user's Skill `name` for an Agent working in `cwd`, read inside the
    /// Adapter. `None` when the Skill is not one `agent.skills` lists for that Agent.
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

    /// A43: the directory of `rup`, when it is absolute.
    /// The `rup` this Launcher's Agents run, by the path it was made with.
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
            sidecar: Some(Sidecar {
                dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/sidecar"),
            }),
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

    /// MC78: this Launcher for an Agent on `machine`, whose cwd, `claude`, settings and launch
    /// files are all found and written there through `host`.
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

    /// HU72: the skills of the Extensions that are on join each lean start's extras plugin.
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

    /// MC43: this Launcher reading the Door's extra instructions from `file`.
    #[must_use]
    pub fn with_door_file(mut self, file: PathBuf) -> Self {
        self.door_file = Some(file);
        self
    }

    /// MC49: this Launcher asking `refusal` of each `door.md` text; a text it names a cause for
    /// is not used, and the last accepted text stays.
    #[must_use]
    pub fn with_door_refusal(mut self, refusal: fn(&str) -> Option<String>) -> Self {
        self.door_refusal = refusal;
        self
    }

    /// LC14: this Launcher for a bundle without `hope`'s `intent` skill. The pinned bundle holds
    /// it, so this is how a Door's start without it is reached.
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

    /// `ROUNDUP_CLAUDE_BIN` names the program (default `claude`); `CLAUDE_CONFIG_DIR`, else `HOME`,
    /// says where its config lives; `ROUNDUP_RUP_BIN`, else the `rup` beside `exe` (the running
    /// Daemon), is what the hooks run. A variable set to nothing counts as unset.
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

    /// AMG6: the program a launch runs as Claude Code, found as the shell finds it and followed
    /// through links (`claude` links to `versions/<version>`); `None` when it is not found.
    pub fn program(&self) -> Option<PathBuf> {
        std::fs::canonicalize(which::which(&self.bin).ok()?).ok()
    }

    /// HU34: the `/` commands and skills of Agent `id`'s own session, asked in its folder with its
    /// own settings file. No bundled runtime offers none.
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

    /// Delete what `prepare` wrote for Agent `id`, for an Agent that never started.
    pub fn discard(dir: &Path, id: &str) -> std::io::Result<()> {
        // `prepare` writes nothing for an id that is not a node id.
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

    /// The names LC7 resolves against, for a Project at `project`.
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
