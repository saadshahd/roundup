use crate::*;

#[derive(Clone)]
pub(crate) struct Jobs {
    rail: Arc<dyn agents::RailRead>,
    pub(crate) sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    agents: Arc<agents::Agents>,
}

impl Jobs {
    pub(crate) fn new(daemon: &Daemon) -> Self {
        Self {
            rail: Arc::clone(&daemon.rail),
            sender: Arc::clone(&daemon.sender),
            agents: Arc::clone(&daemon.agents),
        }
    }

    pub(crate) fn waiting(&self, id: &str) -> bool {
        let is_job = self
            .rail
            .tree()
            .ok()
            .and_then(|nodes| nodes.into_iter().find(|n| n.id == id))
            .is_some_and(|n| n.work().is_some());
        let Some(messages) = self.sender.get().filter(|_| is_job) else {
            return false;
        };
        let history = messages.history().unwrap_or_default();
        let Some(last) = history
            .iter()
            .rev()
            .find(|m| m.from.id == id && m.kind == contracts::message::MessageKind::Question)
        else {
            return false;
        };
        self.agents.live_door(&last.to)
            && !history.iter().any(|r| {
                r.reply_to == Some(last.id)
                    && r.status != contracts::message::MessageStatus::Pending
            })
    }

    pub(crate) fn attempt(&self, id: &str) -> Option<String> {
        self.rail
            .tree()
            .ok()
            .and_then(|nodes| nodes.into_iter().find(|n| n.id == id))
            .and_then(|n| n.attempt().map(|a| a.to_string()))
    }

    pub(crate) fn reported(&self, id: &str, attempt: Option<&str>) -> bool {
        let (Some(attempt), Some(messages)) = (attempt, self.sender.get()) else {
            return false;
        };
        messages
            .result_reports(id)
            .is_ok_and(|reports| reports.iter().any(|r| r.attempt == attempt))
    }

    pub(crate) fn current_reported(&self, id: &str) -> bool {
        self.reported(id, self.attempt(id).as_deref())
    }
}
