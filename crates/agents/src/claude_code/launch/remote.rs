//! MC78: a launch on a Machine. Its cwd is checked there, its `claude` is the one that Machine's
//! `PATH` finds, the user settings the plan reads are that Machine's, and each launch file is
//! written there through herdr-core's file methods (MC32), so the argv names no path of this Mac.
#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use std::process::Output;
use std::time::Duration;

use super::parts::accept_trust;
use super::plan::{self, Facts, Plan};
use super::write::Checked;
use super::*;
use crate::claude_code::conversation::at;
use crate::claude_code::inbox::Session;
use crate::worktree::Machines;
use contracts::agent::Inbox;

/// The longest one probe of a Machine may take.
const LIMIT: Duration = Duration::from_secs(30);

/// MC25: where roundup installs `rup` on a Machine, under its home.
const MACHINE_RUP: &str = ".rupq/bin/rup";

/// MC79: the folder of the Machine's `rup`, then the `PATH` the Machine has.
fn machine_path(rup: &Path, path: &OsString) -> OsString {
    let mut led = rup
        .parent()
        .map_or_else(OsString::new, |dir| dir.as_os_str().to_owned());
    led.push(":");
    led.push(path);
    led
}

/// A Machine and the program that reaches it.
#[derive(Clone)]
pub(super) struct Remote {
    machine: String,
    host: Arc<dyn Machines>,
}

/// What a launch found on its Machine.
pub(super) struct Ground {
    remote: Remote,
    home: PathBuf,
    path: OsString,
    pub claude: String,
}

impl Remote {
    pub fn new(machine: &str, host: Arc<impl Machines + 'static>) -> Self {
        Self {
            machine: machine.to_owned(),
            host,
        }
    }

    fn failed(&self, what: impl std::fmt::Display) -> RpcError {
        RpcError::internal(format!("Machine {}: {what}", self.machine))
    }

    /// `script` run by `sh` on the Machine with `args` as `$1`, `$2`…
    fn sh(&self, script: &str, args: &[&Path]) -> Result<Output, RpcError> {
        let mut argv = ["sh", "-c", script, "sh"].map(str::to_owned).to_vec();
        argv.extend(args.iter().map(|arg| arg.to_string_lossy().into_owned()));
        self.host
            .exec(&self.machine, Path::new("/"), &argv, LIMIT)
            .map_err(|err| self.failed(err))
    }

    fn succeeds(&self, script: &str, args: &[&Path]) -> Result<(), RpcError> {
        let out = self.sh(script, args)?;
        if out.status.success() {
            return Ok(());
        }
        Err(self.failed(String::from_utf8_lossy(&out.stderr).trim()))
    }

    fn output(&self, script: &str, args: &[&Path]) -> Result<Option<String>, RpcError> {
        let out = self.sh(script, args)?;
        Ok(out
            .status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .filter(|text| !text.is_empty()))
    }

    fn is_symlink(&self, path: &Path) -> Result<bool, RpcError> {
        Ok(self.sh("test -L \"$1\"", &[path])?.status.success())
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), RpcError> {
        self.host
            .write_file(&self.machine, path, bytes)
            .map_err(|err| self.failed(format!("{}: {err}", path.display())))
    }

    /// A13: `bytes` as the file `path`, never through a link that stands there.
    fn put(&self, path: &Path, bytes: &[u8]) -> Result<(), RpcError> {
        if self.is_symlink(path)? {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "{} is a symlink on Machine {}",
                    path.display(),
                    self.machine
                ),
            ));
        }
        self.write(path, bytes)
    }

    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.host
            .read_file(&self.machine, path)
            .map(String::into_bytes)
    }

    /// Put `dir`'s files, and those of its folders, at `to` on the Machine.
    fn copy_tree(&self, dir: &Path, to: &Path, depth: usize) -> Result<(), RpcError> {
        let entries = std::fs::read_dir(dir).map_err(RpcError::internal)?;
        for entry in entries {
            let entry = entry.map_err(RpcError::internal)?;
            let target = to.join(entry.file_name());
            match std::fs::metadata(entry.path()) {
                Ok(meta) if meta.is_dir() && depth < 8 => {
                    self.copy_tree(&entry.path(), &target, depth + 1)?;
                }
                Ok(meta) if meta.is_file() => {
                    let bytes = std::fs::read(entry.path()).map_err(RpcError::internal)?;
                    self.write(&target, &bytes)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Launcher {
    pub(in crate::claude_code) fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// MC83: the live session listening on `socket` on the Machine, found as `session` finds it
    /// here: from the session and key files in the Machine's `~/.claude/sessions`.
    pub(in crate::claude_code) fn session_remote(&self, socket: &Path) -> Option<Session> {
        let remote = self.remote.as_ref()?;
        let home = remote.output("printf %s \"$HOME\"", &[]).ok()??;
        let sessions = Path::new(&home).join(".claude/sessions");
        let listing = remote.output("ls -1 \"$1\"", &[&sessions]).ok()??;
        let names: Vec<&str> = listing.lines().collect();
        let read = |name: &str| -> Option<Value> {
            serde_json::from_slice(&remote.read(&sessions.join(name)).ok()?).ok()
        };
        let (pid, protocol, id) = names.iter().find_map(|name| {
            let pid = name.strip_suffix(".json")?;
            let session = read(name)?;
            (at(&session, "messagingSocketPath").as_str()? == socket.to_str()?
                && remote
                    .sh("kill -0 \"$1\"", &[Path::new(pid)])
                    .ok()?
                    .status
                    .success())
            .then(|| {
                let id = at(&session, "sessionId").as_str()?.to_owned();
                Some((pid.to_owned(), at(&session, "peerProtocol").as_u64(), id))
            })?
        })?;
        let token = names.iter().find_map(|name| {
            name.strip_prefix(&format!("{pid}."))?
                .strip_suffix(".key")?;
            at(&read(name)?, "peerToken").as_str().map(str::to_owned)
        })?;
        Some(Session {
            id,
            protocol,
            token,
        })
    }

    /// MC83: `body` to the socket on the Machine, through herdr-core's file and exec methods. The
    /// file waits in the Agent's private run folder only while `socat` reads it. Any failure, an
    /// away Machine included, leaves the notes pending to be sent again.
    pub(in crate::claude_code) fn deliver_remote(
        &self,
        socket: &Path,
        body: &[u8],
    ) -> Result<(), Inbox> {
        let remote = self.remote.as_ref().ok_or(Inbox::Missing)?;
        let file = socket.with_extension("note");
        remote.write(&file, body).map_err(|_| Inbox::Missing)?;
        let out = remote.sh(
            "socat -u \"FILE:$1\" \"UNIX-CONNECT:$2\"; status=$?; rm -f \"$1\"; exit $status",
            &[&file, socket],
        );
        match out {
            Ok(out) if out.status.success() => Ok(()),
            _ => Err(Inbox::Missing),
        }
    }

    /// What a launch on `remote` finds: the cwd as the Machine resolves it, its home, its `PATH`
    /// and its `claude`.
    pub(super) fn check_remote(
        &self,
        remote: &Remote,
        request: &Request<'_>,
    ) -> Result<Checked, RpcError> {
        let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
        let id = AgentId::parse(request.id)
            .ok_or_else(|| invalid(format!("{:?} is not a node id", request.id)))?;
        let cwd = remote
            .output("cd \"$1\" && pwd -P", &[request.cwd])?
            .ok_or_else(|| {
                invalid(format!(
                    "cwd {} is unusable on Machine {}",
                    request.cwd.display(),
                    remote.machine
                ))
            })?;
        let var = |script: &str, what: &str| {
            remote
                .output(script, &[])?
                .ok_or_else(|| remote.failed(format!("{what} is not set")))
        };
        let home = var("printf %s \"$HOME\"", "HOME")?;
        let path = var("printf %s \"$PATH\"", "PATH")?;
        let claude = self.remote_executable(remote)?;
        let project = &self.remote_root(remote, request.folders.project, &home)?;
        let paths = Paths::new(&project.join(".roundup"), id);
        if remote.is_symlink(&paths.agents)? {
            return Err(invalid(format!(
                "{} is a symlink on Machine {}",
                paths.agents.display(),
                remote.machine
            )));
        }
        Ok(Checked {
            id,
            cwd: cwd.into(),
            project: project.clone(),
            paths,
            ground: Some(Ground {
                remote: remote.clone(),
                home: home.into(),
                path: path.into(),
                claude,
            }),
        })
    }

    fn remote_root(
        &self,
        remote: &Remote,
        project: &Path,
        home: &str,
    ) -> Result<PathBuf, RpcError> {
        let root = match &self.folder {
            Some(folder) if folder.as_deref() != Some(remote.machine.as_str()) => Path::new(home)
                .join(".roundup")
                .join("clones")
                .join(crate::worktree::path_key(project)),
            _ => project.to_owned(),
        };
        remote
            .output("cd \"$1\" && pwd -P", &[root.as_path()])?
            .map(|_| root.clone())
            .ok_or_else(|| {
                RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "Project folder {} is missing on Machine {}",
                        root.display(),
                        remote.machine
                    ),
                )
            })
    }

    fn remote_executable(&self, remote: &Remote) -> Result<String, RpcError> {
        let named = Path::new(&self.bin);
        if named.components().count() > 1 || named.is_absolute() {
            return Ok(self.bin.clone());
        }
        remote
            .output("command -v \"$1\"", &[named])?
            .ok_or_else(|| {
                remote.failed(format!("Claude executable {} not found on PATH", self.bin))
            })
    }

    /// Everything the plan reads, from the Machine.
    pub(super) fn read_facts_remote(
        &self,
        ground: &Ground,
        request: &Request<'_>,
        checked: &Checked,
        role: Role,
    ) -> Result<Facts, RpcError> {
        let remote = &ground.remote;
        let config = ground.home.join(".claude");
        let rup = ground.home.join(MACHINE_RUP);
        let read = |file: &Path| remote.read(file);
        let carried = user_settings_read(&read, &config, &checked.project)
            .map_err(|err| remote.failed(err))?;
        let defaults = plan::defaults(&carried);
        let inherited_mode = match request.facts.permission {
            Permission::Inherit => {
                super::super::inbox::default_mode_read(&read, &config, &checked.project)
            }
            _ => String::new(),
        };
        let mut delivery = match &request.facts.lean {
            Some(_) => extras::Delivery {
                skills: self.extension_skills(),
                ..Default::default()
            },
            None => extras::Delivery::default(),
        };
        // MC80: a lean launch gets the bundled plugins, from the folder the Machine holds them in.
        // A user's enabled install of the same name takes precedence (LC5), and a user's `hope`
        // there is the install the Machine holds, which the Door reads for the skill (MC81).
        let mut missing_intent = false;
        let mut bundled = Vec::new();
        if let Some(lean) = lean_of(role, request.facts) {
            let names = profile(if lean.scout { Role::Scout } else { role }).bundled_plugins;
            missing_intent = role == Role::Door
                && match enabled_plugin(&carried, "hope") {
                    Some(key) => !user_hope_has_intent(&read, &config, key),
                    None => self.lacks_intent || !plugins::has_intent(),
                };
            for name in names {
                if enabled_plugin(&carried, name).is_none() && !(*name == "hope" && missing_intent)
                {
                    bundled.push((*name).to_owned());
                    delivery.plugins.push(
                        Paths::new(&checked.project.join(".roundup"), checked.id)
                            .plugins
                            .join(name),
                    );
                }
            }
        }
        Ok(Facts {
            carried,
            defaults,
            missing_intent,
            bundled,
            delivery,
            path: machine_path(&rup, &ground.path),
            rup,
            inherited_mode,
            socket: checked
                .paths
                .agents
                .join("run")
                .join(format!("{}.sock", checked.id)),
        })
    }

    /// Put the plan on the Machine through its file methods.
    pub(super) fn write_remote(
        &self,
        ground: &Ground,
        plan: &Plan,
        checked: &Checked,
    ) -> Result<(), RpcError> {
        let remote = &ground.remote;
        let paths = &checked.paths;
        let json = |value: &Value| serde_json::to_vec_pretty(value).map_err(RpcError::internal);
        remote.put(&paths.settings, &json(&plan.settings)?)?;
        match &plan.mcp_config {
            Some(config) => remote.put(&paths.mcp_config, &json(config)?)?,
            None => remote.succeeds("rm -f \"$1\"", &[&paths.mcp_config])?,
        }
        remote.put(&paths.brief, plan.brief.as_bytes())?;
        self.trust_remote(ground, &checked.cwd)?;
        if !plan.skills.is_empty() {
            let folder = &paths.extras;
            if remote.is_symlink(folder)? {
                return Err(RpcError::internal(format!(
                    "{} is a symlink on Machine {}",
                    folder.display(),
                    remote.machine
                )));
            }
            remote.succeeds("rm -rf \"$1\"", &[folder])?;
            remote.write(
                &folder.join(".claude-plugin/plugin.json"),
                br#"{"name":"roundup-extras","version":"0.0.1"}"#,
            )?;
            for (name, source) in &plan.skills {
                remote.copy_tree(source, &folder.join("skills").join(name), 0)?;
            }
        }
        if !plan.bundled.is_empty() {
            self.deliver_plugins(ground, &paths.plugins, &plan.bundled)?;
        }
        if let Some(run) = plan.socket.parent() {
            remote.succeeds("mkdir -p -m 700 \"$1\"", &[run])?;
        }
        remote.succeeds("rm -f \"$1\"", &[&plan.socket])
    }

    /// MC80: the bundled plugins `names` replace `folder` on the Machine.
    fn deliver_plugins(
        &self,
        ground: &Ground,
        folder: &Path,
        names: &[String],
    ) -> Result<(), RpcError> {
        let remote = &ground.remote;
        if remote.is_symlink(folder)? {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "{} is a symlink on Machine {}",
                    folder.display(),
                    remote.machine
                ),
            ));
        }
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let files = plugins::files(&names).map_err(RpcError::internal)?;
        remote.succeeds("rm -rf \"$1\"", &[folder])?;
        for (path, bytes) in files {
            remote.write(&folder.join(path), &bytes)?;
        }
        Ok(())
    }

    /// The Machine's Claude config trusts `cwd`, as `trust` does here.
    fn trust_remote(&self, ground: &Ground, cwd: &Path) -> Result<(), RpcError> {
        let remote = &ground.remote;
        let file = ground.home.join(".claude.json");
        let config = match remote.host.read_file(&remote.machine, &file) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|err| remote.failed(format!("{}: {err}", file.display())))?,
            Err(err) if err.kind() == ErrorKind::NotFound => json!({}),
            Err(err) => return Err(remote.failed(format!("{}: {err}", file.display()))),
        };
        let config = accept_trust(config, cwd)
            .map_err(|err| remote.failed(format!("{}: {err}", file.display())))?;
        remote.write(
            &file,
            &serde_json::to_vec_pretty(&config).map_err(RpcError::internal)?,
        )
    }

    /// The settings file the launch wrote, read back from the Machine.
    pub(super) fn read_back_remote(&self, path: &Path) -> Result<Value, RpcError> {
        let remote = self
            .remote
            .as_ref()
            .ok_or_else(|| RpcError::internal("launch is not on a Machine"))?;
        serde_json::from_slice(&remote.read(path).map_err(|err| remote.failed(err))?)
            .map_err(RpcError::internal)
    }
}

/// MC81: whether the `hope` install that `key` names in the Machine's `installed_plugins.json`
/// holds the `intent` skill; an unreadable file or install counts as not holding it.
fn user_hope_has_intent(
    read: &dyn Fn(&Path) -> std::io::Result<Vec<u8>>,
    config: &Path,
    key: &str,
) -> bool {
    let Ok(bytes) = read(&config.join("plugins/installed_plugins.json")) else {
        return false;
    };
    let Ok(installed) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let Some(install) = installed
        .get("plugins")
        .and_then(|plugins| plugins.get(key))
        .and_then(|installs| installs.get(0).or(Some(installs)))
        .and_then(|install| install.get("installPath"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    read(&Path::new(install).join("skills/intent/SKILL.md")).is_ok()
}
