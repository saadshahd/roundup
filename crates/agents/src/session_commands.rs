use std::path::Path;

use contracts::Actor;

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
            .observe(Actor::daemon(), id, attempt, Observation::Commands(list));
    }
}

impl crate::Shared {
    pub(crate) async fn queue_before_session(
        self: &std::sync::Arc<Self>,
        id: &str,
        text: &str,
    ) -> Result<(), crate::steer_error::SteerError> {
        self.coordinate(contracts::Actor::daemon(), id, None, text.to_owned())
            .await
            .map(drop)
    }

    pub(crate) fn session_pending(&self, id: &str) -> bool {
        use crate::agent::{Runs, Slot};
        matches!(self.runs().slot(id), Some(Slot::Running(run))
            if run.session_started().is_none()
                && !run.ended()
                && !run.closing()
                && run.view().status.as_ref().is_some_and(|s| s.kind == contracts::Kind::Working && s.label == "starting"))
    }
}
