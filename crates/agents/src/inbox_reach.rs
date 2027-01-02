use super::*;

impl Agents {
    pub(super) async fn inbox_launcher_on_core(
        &self,
        id: &str,
    ) -> std::borrow::Cow<'_, claude_code::Launcher> {
        let Ok(node) = crate::rail::agent_id(id) else {
            return std::borrow::Cow::Borrowed(&self.launcher);
        };
        let reached = self
            .shared
            .on_state(crate::core::here!(), move |state| {
                let rail = state.rail();
                let machine = rail.machine(node)?;
                Some((machine, rail.get_machine().ok().flatten()))
            })
            .await;
        match reached {
            Some((machine, host)) => std::borrow::Cow::Owned(self.launcher.on_machine(
                Some(&machine),
                Arc::clone(&self.shared.terminals),
                host.as_deref(),
            )),
            None => std::borrow::Cow::Borrowed(&self.launcher),
        }
    }

    pub async fn transcript_end(&self, id: &str) -> Option<contracts::message::TranscriptEnd> {
        let agent = crate::rail::agent_id(id).ok()?;
        let followed = self.shared.events.inbox.transcript(id);
        let (adapter, conversation) = self
            .shared
            .on_state(crate::core::here!(), move |state| {
                let rail = state.rail();
                let engine = rail.node(agent).ok()?.engine();
                let conversation = rail.conversation(agent).ok()??.0;
                Some((models::adapter(engine.as_deref()).ok()?, conversation))
            })
            .await?;
        crate::lane::unlaned()
            .blocking(move || {
                let var = |name: &str| std::env::var_os(name);
                let file = match adapter {
                    models::Adapter::Codex => {
                        crate::codex::session_file(var, &conversation).ok()??
                    }
                    models::Adapter::Agy => crate::agy::transcript(var, &conversation)?,
                    models::Adapter::ClaudeCode => followed?,
                    models::Adapter::OpenCode => return None,
                };
                let bytes = std::fs::metadata(&file).ok()?.len();
                Some(contracts::message::TranscriptEnd {
                    path: file.to_str()?.to_owned(),
                    bytes: i64::try_from(bytes).ok()?,
                })
            })
            .await
    }

    pub async fn stored(&self, id: &str, message: u32) -> Option<crate::Stored> {
        let session = self.opencode_session(id).await?;
        crate::lane::unlaned()
            .blocking(move || opencode::stored(&|name| std::env::var_os(name), &session, message))
            .await
    }

    pub async fn queue_waits(&self, id: &str) -> bool {
        let Some(session) = self.opencode_session(id).await else {
            return false;
        };
        crate::lane::unlaned()
            .blocking(move || opencode::queue_waits(&|name| std::env::var_os(name), &session))
            .await
    }

    async fn opencode_session(&self, id: &str) -> Option<String> {
        let agent = crate::rail::agent_id(id).ok()?;
        self.shared
            .on_state(crate::core::here!(), move |state| {
                let rail = state.rail();
                let engine = rail.node(agent).ok()?.engine();
                let session = rail.conversation(agent).ok()??.0;
                (models::adapter(engine.as_deref()) == Ok(models::Adapter::OpenCode))
                    .then_some(session)
            })
            .await
    }
}
