//! The start seam: one Engine's argv, env and the Terminal behind it.
#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use super::*;

impl Agents {
    /// Start Claude Code as `launch` says: its Origin, when its Terminal is recorded and how it asks
    /// for permission.
    #[async_recursion::async_recursion]
    pub(crate) async fn start<'a: 'async_recursion>(
        &self,
        launch: Launch<'a>,
    ) -> Result<terminal::Spawned, RpcError> {
        let Launch {
            id,
            attempt,
            cwd,
            origin,
            attach,
            permission,
            size,
            ..
        } = launch;
        let (resume, forking) = match origin {
            Origin::Fresh => (None, false),
            Origin::Resume(conversation) => (Some(conversation), false),
            Origin::Offshoot(conversation) => (Some(conversation), true),
        };
        let launcher = if forking || (resume.is_some() && self.shared.git.is_brought(id)) {
            self.launcher.forking()
        } else {
            self.launcher.clone()
        };
        let node = self.shared.rail().node(crate::rail::agent_id(id)?)?;
        let adapter = models::adapter(node.engine().as_deref())?;
        if adapter != models::Adapter::ClaudeCode {
            if forking {
                return Err(RpcError::conflict(
                    "only Claude Code continues a conversation as a new session",
                ));
            }
            return self.start_tui(adapter, &node, launch, resume).await;
        }
        let launcher = launcher.on_machine(
            node.machine().as_deref(),
            Arc::clone(&self.shared.terminals),
            self.shared.rail().get_machine()?.as_deref(),
        );
        let role = match node.kind() {
            NodeKind::Workstream => Role::Door,
            _ => Role::Agent,
        };
        let pair = LaunchFacts {
            naming_guide: self.shared.wiring.naming()?.guide,
            automatic_reports: self.shared.wiring.automatic_reports()?,
            permission,
            model: node.model(),
            effort: node.effort(),
            mcp_off: !models::mcp_on(
                self.shared.mcp_env.as_deref(),
                self.shared.rail().get_mcp()?.on,
            ),
            lean: Launcher::load_lean(&self.dir, id)?,
            start_settings: Launcher::load_start_settings(&self.dir, id)?,
            extra_dirs: Launcher::load_extra_dirs(&self.dir, id)?,
        };
        let started = attempt.to_owned();
        let adopted = node.worktree().map(|worktree| PathBuf::from(worktree.path));
        let (argv, env, unset) = launcher
            .launch_on(&claude_code::Request {
                folders: claude_code::Folders {
                    project: self.project_dir(),
                    data: &self.dir,
                    adopted: adopted.as_deref(),
                },
                id,
                attempt,
                cwd,
                resume,
                role,
                facts: &pair,
            })
            .await?;
        self.retain_worktree(id).await?;
        let exec = std::time::Instant::now();
        let spawned = self
            .spawn_behind(
                id,
                TerminalSpawn {
                    cwd: cwd.to_string_lossy().into_owned(),
                    command: Some(argv),
                    env,
                    unset,
                    cols: size.0,
                    rows: size.1,
                    machine: node.machine(),
                },
                attach,
            )
            .await?;
        crate::worktree::spawn_trace(id, "exec", exec);
        self.shared.keep_spares_later();
        self.shared.refresh_remote_later();
        self.shared.watch_channel(id, &started);
        if role == Role::Door
            && let Some(marker) = claude_code::settings_marker(&self.dir, id)
        {
            self.shared
                .scan_door(id, marker.to_string_lossy().into_owned())?;
        }
        Ok(spawned)
    }

    fn brief_flags(&self) -> Result<(bool, bool), RpcError> {
        let mcp = models::mcp_on(
            self.shared.mcp_env.as_deref(),
            self.shared.rail().get_mcp()?.on,
        );
        Ok((mcp, self.shared.wiring.automatic_reports()?))
    }

    /// OA2, OA10, OA11, CA2, AY2: start a TUI Adapter's program as `launch` says. Its launch
    /// carries the opening prompt, and the vendor offers no Machine seam to pass on; agy and
    /// opencode take a saved conversation to resume and a permission mode.
    async fn start_tui(
        &self,
        adapter: models::Adapter,
        node: &RailNode,
        launch: Launch<'_>,
        resume: Option<&str>,
    ) -> Result<terminal::Spawned, RpcError> {
        let Launch {
            id,
            attempt,
            cwd,
            attach,
            size,
            prompt,
            permission,
            ..
        } = launch;
        let (mcp, automatic_reports) = self.brief_flags()?;
        let (data, id_text, cwd_path) = (self.dir.clone(), id.to_owned(), cwd.to_owned());
        let (attempt_text, resume_id) = (attempt.to_string(), resume.map(str::to_owned));
        let (prompt, machine) = (prompt.map(str::to_owned), node.machine());
        let (model, effort, rup) = (node.model(), node.effort(), self.launcher.rup().to_owned());
        let extra_dirs = Launcher::load_extra_dirs(&self.dir, id)?;
        let role = match node.kind() {
            NodeKind::Workstream => Role::Door,
            _ => Role::Agent,
        };
        let (argv, env) = tokio::task::spawn_blocking(move || {
            if adapter == models::Adapter::Agy {
                return agy::launch(&agy::Request {
                    data: &data,
                    id: &id_text,
                    attempt: &attempt_text,
                    cwd: &cwd_path,
                    prompt: prompt.as_deref(),
                    model: model.as_deref(),
                    chosen: model.as_deref().is_some_and(|model| !agy::is_tier(model)),
                    effort: effort.as_deref(),
                    mcp,
                    reports: automatic_reports,
                    rup: &rup,
                    resume: resume_id.as_deref(),
                    machine: machine.as_deref(),
                    permission,
                    role,
                    extra_dirs: &extra_dirs,
                });
            }
            if adapter == models::Adapter::Codex {
                return codex::launch(&codex::Request {
                    data: &data,
                    id: &id_text,
                    attempt: &attempt_text,
                    cwd: &cwd_path,
                    prompt: prompt.as_deref(),
                    model: model.as_deref(),
                    effort: effort.as_deref(),
                    mcp,
                    reports: automatic_reports,
                    role,
                    rup: &rup,
                    resume: resume_id.as_deref(),
                    machine: machine.as_deref(),
                });
            }
            opencode::launch(&opencode::Request {
                data: &data,
                id: &id_text,
                attempt: &attempt_text,
                cwd: &cwd_path,
                prompt: prompt.as_deref(),
                model: model.as_deref(),
                mcp,
                reports: automatic_reports,
                role,
                rup: &rup,
                resume: resume_id.as_deref(),
                permission,
                machine: machine.as_deref(),
            })
        })
        .await
        .map_err(RpcError::internal)??;
        self.retain_worktree(id).await?;
        let exec = std::time::Instant::now();
        let spawned = self
            .spawn_behind(
                id,
                TerminalSpawn {
                    cwd: cwd.to_string_lossy().into_owned(),
                    command: Some(argv),
                    env,
                    unset: Vec::new(),
                    cols: size.0,
                    rows: size.1,
                    machine: None,
                },
                attach,
            )
            .await?;
        crate::worktree::spawn_trace(id, "exec", exec);
        self.shared.keep_spares_later();
        self.shared.refresh_remote_later();
        self.shared.watch_channel(id, attempt.as_str());
        Ok(spawned)
    }
}
