use super::*;

impl Shared {
    pub(super) fn retry_ends(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.events
            .retry_ends
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
}

impl crate::core::State<'_> {
    pub(super) fn stop_a_repeat(&self, id: &str, cause: String) -> String {
        let repeated = self
            .shared()
            .retry_ends()
            .insert(id.to_owned(), cause.clone())
            == Some(cause.clone());
        if !repeated {
            return cause;
        }
        self.shared().retry_ends().remove(id);
        let terminal = match self.runs().slot(id) {
            Some(Slot::Resuming { terminal_id, .. }) => terminal_id.clone(),
            _ => None,
        };
        let lines = terminal
            .and_then(|terminal| self.shared().terminals.read_screen(&terminal, None).ok())
            .map(|screen| screen.lines)
            .unwrap_or_default();
        let tail = lines
            .iter()
            .rev()
            .take(5)
            .rev()
            .cloned()
            .collect::<Vec<_>>();
        format!(
            "{cause}; Retry stopped: it ended the same way twice. Claude Code's last output: {}",
            tail.join(" | ")
        )
    }
}
