#![deny(clippy::fn_params_excessive_bools)]

use super::*;

impl Launcher {
    pub fn command_on(&self, request: &Request<'_>) -> Result<rpc::busy::Command, RpcError> {
        let Request { id, cwd, .. } = *request;
        let argv = self.prepare_on(request)?;
        let (Some((program, args)), Some(settings_path)) = (argv.split_first(), argv.get(2)) else {
            return Err(RpcError::internal("launch argv lacks the settings path"));
        };
        let path = if self.remote.is_none()
            && let Some(dir) = self.rup.parent().filter(|dir| dir.is_absolute())
        {
            let inherited = std::env::var_os("PATH").unwrap_or_default();
            let paths = std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&inherited));
            std::env::join_paths(paths).ok()
        } else {
            None
        };
        let mut command = rpc::busy::command(match &path {
            Some(path) => crate::worktree::resolve(program, path),
            None => program.into(),
        });
        command.args(args).current_dir(cwd);
        let settings: Value = if self.remote.is_some() {
            self.read_back_remote(Path::new(settings_path))?
        } else {
            serde_json::from_slice(&std::fs::read(settings_path).map_err(RpcError::internal)?)
                .map_err(RpcError::internal)?
        };
        for key in [
            "CLAUDE_CODE_ENABLE_FUNCTION_HOOKS",
            "CLAUDE_CODE_PLUGIN_DIR_WATCH",
            "CLAUDE_CODE_DISABLE_BG_EXIT_HANDOFF",
            super::plan::NO_FLICKER,
        ] {
            if !self.user_defaults.contains(key)
                && let Some(value) = settings
                    .get("env")
                    .and_then(|env| env.get(key))
                    .and_then(Value::as_str)
            {
                command.env(key, value);
            }
        }
        if let Some(value) = settings
            .get("env")
            .and_then(|env| env.get(super::plan::CODE_MODE))
            .and_then(Value::as_str)
        {
            command.env(super::plan::CODE_MODE, value);
        }
        for marker in super::super::MARKERS {
            command.env_remove(marker);
        }
        if request.facts.effort.is_some() {
            command.env_remove(super::super::models::EFFORT_VARIABLE);
        }
        command.env("ROUNDUP_AGENT", id);
        if let Ok(socket) = rpc::socket_path() {
            command.env("RUPD_SOCKET", socket);
        }
        command.env(crate::guard::marks::PROJECT_DATA, request.folders.data);
        if self.remote.is_none() {
            match super::lower::script(request.folders.data) {
                Ok(script) => {
                    command.env(super::lower::SHELL_PREFIX, script);
                }
                Err(err) => log::warn!(
                    "agent {id}: its commands keep their priority, the lowering script was not written: {err}"
                ),
            }
        }
        if request.role != Role::Door
            && lean_of(request.role, request.facts).is_some()
            && !self.user_defaults.contains(SUBAGENT_CACHE_TTL)
        {
            command.env(SUBAGENT_CACHE_TTL, "5m");
        }
        if let Some(path) = path {
            command.env("PATH", path);
        }
        Ok(command)
    }

    pub async fn launch_on(
        &self,
        request: &Request<'_>,
    ) -> Result<(Vec<String>, BTreeMap<String, String>, Vec<String>), RpcError> {
        let Request {
            folders,
            id,
            attempt,
            cwd,
            resume,
            role,
            facts: pair,
        } = *request;
        let adopted = folders.adopted.map(Path::to_owned);
        let (launcher, project, data, id, attempt, cwd, resume, pair) = (
            self.clone(),
            folders.project.to_owned(),
            folders.data.to_owned(),
            id.to_owned(),
            attempt.to_owned(),
            cwd.to_owned(),
            resume.map(str::to_owned),
            pair.clone(),
        );
        let lean = lean_of(role, &pair);
        let (resume_given, id_text) = (resume.is_some(), id.clone());
        let bundled = match &lean {
            None => profile(Role::Agent).bundled_plugins,
            Some(lean) => profile(if lean.scout { Role::Scout } else { role }).bundled_plugins,
        };
        let command = crate::lane::unlaned()
            .joined(move || {
                launcher.command_on(&Request {
                    folders: Folders {
                        project: &project,
                        data: &data,
                        adopted: adopted.as_deref(),
                    },
                    id: &id,
                    attempt: &attempt,
                    cwd: &cwd,
                    resume: resume.as_deref(),
                    role,
                    facts: &pair,
                })
            })
            .await
            .map_err(RpcError::internal)??;
        let mut argv = std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let unset: Vec<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        let mut env: BTreeMap<String, String> = command
            .get_envs()
            .filter_map(|(key, value)| {
                Some((
                    key.to_string_lossy().into_owned(),
                    value?.to_string_lossy().into_owned(),
                ))
            })
            .collect();
        if self.remote.is_none() {
            self.bundle(folders, role, bundled, &mut argv, &mut env)
                .await?;
        }
        if let Some(mut lean) = lean.filter(|lean| lean.fresh_brief && resume_given) {
            lean.fresh_brief = false;
            Self::save_lean(folders.data, &id_text, &lean)?;
        }
        Ok((argv, env, unset))
    }

    async fn bundle(
        &self,
        folders: Folders<'_>,
        role: Role,
        bundled: &[&str],
        argv: &mut Vec<String>,
        env: &mut BTreeMap<String, String>,
    ) -> Result<(), RpcError> {
        let data = folders.data.canonicalize().map_err(RpcError::internal)?;
        let delivery = self
            .plugins
            .get_or_try_init(|| async {
                let dir = data.clone();
                let plugins = crate::lane::unlaned()
                    .joined(move || plugins::materialize(&dir))
                    .await
                    .map_err(RpcError::internal)?
                    .map_err(RpcError::internal)?;
                let executable = self.executable()?;
                let runtime = plugins
                    .runtime(&executable)
                    .await
                    .map_err(RpcError::internal)?;
                Ok::<_, RpcError>(Delivery {
                    data: data.clone(),
                    plugins,
                    runtime,
                })
            })
            .await?;
        if delivery.data != data {
            return Err(RpcError::internal(
                "Q11 Launcher belongs to another Project data directory",
            ));
        }
        let command = delivery
            .runtime
            .command(&delivery.plugins)
            .map_err(RpcError::internal)?;
        let command = command.as_std();
        *argv
            .first_mut()
            .ok_or_else(|| RpcError::internal("launch argv is empty"))? =
            command.get_program().to_string_lossy().into_owned();
        let settings =
            user_settings(&self.conversation_dir, folders.project).map_err(RpcError::internal)?;
        let missing_intent = self.door_lacks_intent(role, &settings, folders.project);
        let args: Vec<_> = command.get_args().collect();
        for pair in args.chunks(2) {
            let [_, dir] = pair else {
                return Err(RpcError::internal("plugin arguments are not pairs"));
            };
            let named = Path::new(dir).file_name().and_then(OsStr::to_str);
            if named.is_some_and(|name| {
                bundled.contains(&name)
                    && enabled_plugin(&settings, name).is_none()
                    && !(name == "hope" && missing_intent)
            }) {
                argv.extend(pair.iter().map(|arg| arg.to_string_lossy().into_owned()));
            }
        }
        for (key, value) in command.get_envs() {
            let key = key.to_string_lossy();
            if !self.user_defaults.contains(key.as_ref())
                && let Some(value) = value
            {
                env.entry(key.into_owned())
                    .or_insert_with(|| value.to_string_lossy().into_owned());
            }
        }
        Ok(())
    }

    pub(super) fn executable(&self) -> Result<PathBuf, RpcError> {
        let path = Path::new(&self.bin);
        if path.components().count() > 1 || path.is_absolute() {
            return Ok(path.to_owned());
        }
        std::env::var_os("PATH")
            .and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join(path))
                    .find(|path| {
                        std::fs::metadata(path).is_ok_and(|meta| {
                            meta.is_file() && meta.permissions().mode() & 0o111 != 0
                        })
                    })
            })
            .ok_or_else(|| {
                RpcError::internal(format!(
                    "Q11 Claude executable {} not found on PATH",
                    self.bin
                ))
            })
    }
}
