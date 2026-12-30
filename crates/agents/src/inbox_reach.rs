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
            .on_core(crate::core::here!(), move |shared| {
                let rail = shared.rail();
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
}
