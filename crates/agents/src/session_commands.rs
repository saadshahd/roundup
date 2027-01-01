use std::path::Path;
use std::sync::Arc;

use contracts::Actor;
use rpc::RpcError;

use crate::{Agents, Observation};

impl Agents {
    pub(crate) async fn ask_commands(&self, id: &str, attempt: &str, cwd: &Path) {
        let list = match self.launcher.commands(&self.dir, id, cwd).await {
            Ok(list) => list,
            Err(err) => {
                log::warn!("agents: {id}: no session commands: {err}");
                Vec::new()
            }
        };
        let _ = self
            .shared
            .observe_on_core(Actor::daemon(), id, attempt, Observation::Commands(list))
            .await;
    }
}

impl crate::Shared {
    pub(crate) async fn observe_on_core(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
    ) -> Result<Option<i64>, RpcError> {
        let tool_git = match &observation {
            Observation::Signal(payload) => self.read_tool_git_in_lane(id, payload).await,
            _ => crate::tool_git::ToolGit::default(),
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        self.on_state(crate::core::here!(), move |state| {
            state
                .shared()
                .observe_read(actor, &id, &attempt, observation, tool_git)
        })
        .await
    }

    pub(crate) async fn queue_before_session(
        self: &std::sync::Arc<Self>,
        id: &str,
        text: &str,
    ) -> Result<(), crate::steer_error::SteerError> {
        self.coordinate(contracts::Actor::daemon(), id, None, text.to_owned())
            .await
            .map(drop)
    }
}

impl crate::core::State<'_> {
    pub(crate) fn session_pending(&self, id: &str) -> bool {
        use crate::agent::{Runs, Slot};
        matches!(self.runs().slot(id), Some(Slot::Running(run))
            if run.session_started().is_none()
                && !run.ended()
                && !run.closing()
                && run.view().status.as_ref().is_some_and(|s| s.kind == contracts::Kind::Working && s.label == "starting"))
    }
}
