#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use super::plan::{self, Facts, Plan, Spec};
use super::remote::Ground;
use super::*;
use crate::id::AgentId;
use crate::launch_files::{node_id, usable_cwd, version_output};

pub(super) struct Checked {
    pub id: AgentId,
    pub cwd: PathBuf,
    pub project: PathBuf,
    pub paths: Paths,
    pub ground: Option<Ground>,
}

impl Launcher {
    pub fn prepare(
        &self,
        folders: Folders<'_>,
        id: &str,
        attempt: &str,
        cwd: &Path,
        resume: Option<&str>,
        role: Role,
    ) -> Result<Vec<String>, RpcError> {
        self.prepare_on(&Request {
            folders,
            id,
            attempt,
            cwd,
            resume,
            role,
            facts: &LaunchFacts::default(),
        })
    }

    pub fn prepare_on(&self, request: &Request<'_>) -> Result<Vec<String>, RpcError> {
        let checked = self.check(request)?;
        let lean = lean_of(request.role, request.facts);
        let role = match (&lean, request.role) {
            (Some(lean), Role::Agent) if lean.scout => Role::Scout,
            _ => request.role,
        };
        let facts = self.read_facts(request, &checked, role)?;
        let spec = Spec {
            launcher: self,
            id: checked.id,
            attempt: request.attempt,
            role,
            lean,
            resume: request.resume,
            facts: request.facts,
            paths: &checked.paths,
        };
        let mut plan = plan::plan(&spec, facts)?;
        if let (Some(ground), Some(first)) = (&checked.ground, plan.argv.first_mut()) {
            first.clone_from(&ground.claude);
        }
        self.write(&plan, &checked, &request.facts.extra_dirs)?;
        Ok(plan.argv)
    }

    fn check(&self, request: &Request<'_>) -> Result<Checked, RpcError> {
        if let Some(remote) = &self.remote {
            return self.check_remote(remote, request);
        }
        let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
        let Folders {
            project,
            data: dir,
            adopted,
        } = request.folders;
        let id = node_id(request.id)?;
        let cwd = usable_cwd(request.cwd)?;
        if self
            .home
            .as_ref()
            .is_some_and(|home| home.canonicalize().is_ok_and(|home| home == cwd))
        {
            return Err(invalid(format!(
                "cwd {} is the home folder, which is never trusted",
                cwd.display()
            )));
        }
        let dir = dir
            .canonicalize()
            .map_err(|err| RpcError::internal(format!("{}: {err}", dir.display())))?;
        let project = project
            .canonicalize()
            .map_err(|err| RpcError::internal(format!("{}: {err}", project.display())))?;
        let adopted =
            adopted.is_some_and(|path| path.canonicalize().is_ok_and(|path| cwd.starts_with(path)));
        if !cwd.starts_with(&project) && !adopted {
            return Err(invalid(format!(
                "cwd {} is outside the project folder {}",
                cwd.display(),
                project.display()
            )));
        }
        if !self.rup.is_absolute() || !self.rup.is_file() {
            return Err(RpcError::internal(format!(
                "rup not found at {}: hooks could not signal",
                self.rup.display()
            )));
        }
        let paths = Paths::new(&dir, id);
        if is_symlink(&paths.agents) {
            return Err(invalid(format!("{} is a symlink", paths.agents.display())));
        }
        Ok(Checked {
            id,
            cwd,
            project,
            paths,
            ground: None,
        })
    }

    fn read_facts(
        &self,
        request: &Request<'_>,
        checked: &Checked,
        role: Role,
    ) -> Result<Facts, RpcError> {
        if let Some(ground) = &checked.ground {
            return self.read_facts_remote(ground, request, checked, role);
        }
        let Checked { id, project, .. } = checked;
        let delivery = match &request.facts.lean {
            Some(lean) => {
                let mut delivery = extras::resolve(&self.extras_sources(project), &lean.extras)?;
                delivery.skills.extend(self.extension_skills());
                delivery
            }
            None => extras::Delivery::default(),
        };
        let carried = user_settings(&self.conversation_dir, project).map_err(RpcError::internal)?;
        let missing_intent = self.door_lacks_intent(role, &carried, project);
        let defaults = plan::defaults(&carried);
        let inherited_mode = match request.facts.permission {
            Permission::Inherit => {
                super::super::inbox::default_mode(&self.conversation_dir, project)
            }
            _ => String::new(),
        };
        Ok(Facts {
            carried,
            defaults,
            missing_intent,
            bundled: Vec::new(),
            delivery,
            path: self.shell_path(),
            rup: self.rup.clone(),
            takes_interrupt: plan::takes_interrupt(version_output(Path::new(&self.bin)).as_deref()),
            inherited_mode,
            socket: self
                .socket_dir()
                .map_err(RpcError::internal)?
                .join(format!("{id}.sock")),
        })
    }

    fn write(&self, plan: &Plan, checked: &Checked, dirs: &[String]) -> Result<(), RpcError> {
        let id = checked.id;
        match &checked.ground {
            Some(ground) => self.write_remote(ground, plan, checked, dirs)?,
            None => self.write_local(plan, checked, dirs)?,
        }
        self.retained_inboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id.to_string());
        if checked.ground.is_some() {
            self.reattach_inbox(&id.to_string(), &plan.socket);
        }
        let mut modes = self.modes.lock().unwrap_or_else(PoisonError::into_inner);
        match &plan.mode {
            Some(mode) => modes.insert(id.to_string(), mode.clone()),
            None => modes.remove(&id.to_string()),
        };
        Ok(())
    }

    fn write_local(&self, plan: &Plan, checked: &Checked, dirs: &[String]) -> Result<(), RpcError> {
        let Checked { cwd, paths, .. } = checked;
        replace_file(&paths.settings, &plan.settings).map_err(RpcError::internal)?;
        match &plan.mcp_config {
            Some(config) => replace_file(&paths.mcp_config, config).map_err(RpcError::internal)?,
            None if is_symlink(&paths.mcp_config) => {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!("{} is a symlink", paths.mcp_config.display()),
                ));
            }
            None => remove_if_present(&paths.mcp_config)?,
        }
        replace_text(&paths.brief, &plan.brief).map_err(RpcError::internal)?;
        self.trust(cwd, dirs)?;
        if !plan.skills.is_empty() {
            extras::skill_plugin(&paths.extras, &plan.skills)?;
        }
        remove_if_present(&plan.socket)
    }
}

fn remove_if_present(file: &Path) -> Result<(), RpcError> {
    match std::fs::remove_file(file) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(RpcError::internal(err)),
        _ => Ok(()),
    }
}
