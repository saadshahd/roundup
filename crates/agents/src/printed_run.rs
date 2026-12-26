use super::*;
use crate::core::here;
use std::collections::BTreeMap;

impl Agents {
    pub(super) async fn printed_commands_read(
        &self,
        id: &str,
    ) -> Result<(Vec<String>, Option<u64>), RpcError> {
        let wire = id.to_owned();
        let saved = self
            .shared
            .on_core(here!(), move |shared| {
                shared.rail().conversation(crate::rail::agent_id(&wire)?)
            })
            .await?;
        self.printed_from(saved)
    }

    fn printed_from(
        &self,
        saved: Option<(String, String)>,
    ) -> Result<(Vec<String>, Option<u64>), RpcError> {
        match saved {
            Some((conversation, cwd)) => self
                .launcher
                .printed_commands_read(std::path::Path::new(&cwd), &conversation),
            None => Ok((Vec::new(), None)),
        }
    }

    pub(super) async fn run_printed(
        &self,
        ctx: &Ctx,
        params: contracts::agent::RunPrintedParams,
    ) -> Result<Opened, RpcError> {
        let contracts::agent::RunPrintedParams { id, command } = params;
        let wire = id.clone();
        let (node, saved) = self
            .shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let rail = shared.rail();
                let key = crate::rail::agent_id(&wire)?;
                Ok((rail.node(key)?, rail.conversation(key)?))
            })
            .await?;
        if !matches!(node.kind(), NodeKind::Agent | NodeKind::Workstream) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{id} is neither an Agent nor a Workstream"),
            ));
        }
        if !self.printed_from(saved)?.0.contains(&command) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "that command is not one the Agent printed",
            ));
        }
        let terminals = &self.shared.terminals;
        let target = match terminals.claim_free_shell(&id) {
            Some(free) => free,
            None => {
                let cwd = node
                    .worktree()
                    .map(|worktree| worktree.path)
                    .unwrap_or_else(|| self.project_dir().to_string_lossy().into_owned());
                let shell = self.shared.shell.clone();
                let opened = terminals
                    .spawn_shell_owned(
                        &cwd,
                        &shell,
                        &id,
                        BTreeMap::new(),
                        self.default_terminal_size(),
                    )
                    .await?;
                opened.id
            }
        };
        terminals
            .write(&target, format!("{command}\r").as_bytes())
            .await?;
        ctx.touch(contracts::Verb::Wrote, &format!("agent:{id}"))?;
        Ok(Opened {
            terminal_id: target,
        })
    }
}

impl Shared {
    pub(super) fn publish_printed(&self, id: &str, path: &std::path::Path) {
        if let Ok(Some((commands, read_at))) = self.rail_view.launcher.printed_changed_at(id, path)
        {
            self.bus.emit(
                Actor::daemon(),
                EventData::AgentPrintedCommands(Box::new(contracts::agent::PrintedCommandsEvent {
                    id: id.to_owned(),
                    commands,
                    read_at,
                })),
            );
        }
    }
}
