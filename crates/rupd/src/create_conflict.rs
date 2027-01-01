use rpc::{RpcError, code};

pub trait PadNames {
    fn holds_name(&self, name: &str) -> bool;
}

impl PadNames for pads::Pads {
    fn holds_name(&self, name: &str) -> bool {
        self.get(name).ok().flatten().is_some()
    }
}

pub fn judge_create_conflict(
    names: &dyn PadNames,
    name: &str,
    mut error: RpcError,
) -> (RpcError, bool) {
    let exists = error.code == code::CONFLICT && names.holds_name(name);
    if exists {
        error.message = format!(
            "{}; a Pad that exists is changed by `pad_write` or `pad_append`",
            error.message
        );
    }
    (error, exists)
}

const PROJECT_ONLY: &str = "; this Project only";

impl crate::Daemon {
    pub(crate) async fn name_agent_in_pad_error(
        &self,
        actor: &contracts::Actor,
        name: Option<&str>,
        outcome: Result<rpc::Reply, rpc::RpcError>,
    ) -> Result<rpc::Reply, rpc::RpcError> {
        let (Err(err), Some(name)) = (&outcome, name) else {
            return outcome;
        };
        let mut err = err.clone();
        if err.code == rpc::code::NOT_FOUND
            && err.message.contains(PROJECT_ONLY)
            && let Some(id) = self.agents.agent_named(actor, name).await
        {
            err.message = err.message.replacen(
                PROJECT_ONLY,
                &format!(
                    "; {name} is the name of Agent {id}, not a Pad; an Agent is read with rail.tree and its Terminal with terminal_screen, and pad.create makes a Pad{PROJECT_ONLY}"
                ),
                1,
            );
        }
        Err(err)
    }
}
