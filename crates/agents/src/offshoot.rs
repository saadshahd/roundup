use super::*;
use crate::core::here;
use crate::resume::Resumption;

impl Agents {
    pub(super) async fn offshoot(&self, ctx: &Ctx, id: &str) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not fork a conversation",
            ));
        }
        let key = id.to_owned();
        let stopped = self
            .shared
            .on_state(here!(), move |state| match state.runs().slot(&key) {
                None | Some(Slot::Gone) => true,
                Some(Slot::Running(run)) => run.ended(),
                Some(_) => false,
            })
            .await;
        if !stopped {
            return Err(RpcError::conflict(format!("{id} is not stopped")));
        }
        let key = id.to_owned();
        let (conversation, cwd, new) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let mut rail = state.rail();
                let source = rail.node(crate::rail::agent_id(&key)?)?;
                if source.kind() != NodeKind::Agent {
                    return Err(RpcError::conflict(format!("{key} is not an Agent")));
                }
                let Some((conversation, cwd)) = rail.conversation(crate::rail::agent_id(&key)?)?
                else {
                    return Err(RpcError::conflict(format!(
                        "{key} has no saved conversation"
                    )));
                };
                let taken = rail
                    .tree()?
                    .into_iter()
                    .filter(|node| node.parent == source.parent)
                    .map(|node| node.base.name)
                    .collect::<Vec<_>>();
                let name = name::unique(&source.base.name, taken.iter().map(String::as_str));
                let model = source.model();
                let effort = source.effort();
                let engine = source.engine();
                let machine = source.machine();
                let new = rail.insert_agent(rail::NewAgent {
                    name: &name,
                    parent: source.parent.as_deref(),
                    engine: engine.as_deref(),
                    model: model.as_deref(),
                    effort: effort.as_deref(),
                    machine: machine.as_deref(),
                    ..Default::default()
                })?;
                rail.place_after(
                    crate::rail::agent_id(&new.id)?,
                    crate::rail::agent_id(&key)?,
                )?;
                Ok((conversation, cwd, new))
            })
            .await?;
        ctx.emit(EventData::RailChanged);
        let resumed = self
            .resume_conversation(
                ctx,
                &new.id,
                Resumption {
                    ack_bound: RESUME_ACK_BOUND,
                    conversation: Some((&conversation, &cwd)),
                    fork: true,
                    prompt: None,
                    tells_own_stop: true,
                    publication: RailPublication::Immediate,
                    mode: None,
                    permission_mode: None,
                    size: self.default_terminal_size(),
                },
            )
            .await;
        match resumed {
            Ok(node) => Ok(node),
            Err(err) => {
                if err.code != rpc::code::UNKNOWN_OUTCOME {
                    let key = new.id.clone();
                    self.shared
                        .on_state(here!(), move |state| -> Result<_, RpcError> {
                            let mut rail = state.rail();
                            let mut runs = state.runs();
                            runs.forget(&key);
                            state.shared().events.observed.notify_waiters();
                            report_undo(
                                "remove the failed offshoot from the Rail",
                                rail.remove(crate::rail::agent_id(&key)?),
                            );
                            Ok(())
                        })
                        .await?;
                    ctx.emit(EventData::RailChanged);
                }
                Err(err)
            }
        }
    }
}
