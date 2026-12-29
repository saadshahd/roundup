use super::*;

impl Agents {
    /// A caller of the inbox may hold a lock the Rail's holder waits on, so the Rail is only
    /// tried for a bounded while; an Agent whose Machine could not be read is reached here.
    pub(super) fn rail_for_inbox(&self) -> Option<std::sync::MutexGuard<'_, crate::rail::Rail>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
        while std::time::Instant::now() < deadline {
            match self.shared.rail.try_lock() {
                Ok(guard) => return Some(guard),
                Err(std::sync::TryLockError::Poisoned(err)) => return Some(err.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::yield_now();
                }
            }
        }
        None
    }

    /// MC83: the Launcher that reaches Agent `id`'s inbox, on its Machine when it has one.
    pub(super) fn inbox_launcher(&self, id: &str) -> std::borrow::Cow<'_, claude_code::Launcher> {
        let machine = crate::rail::agent_id(id).ok().and_then(|node| {
            let g = self.rail_for_inbox()?;
            g.machine(node)
        });
        match machine {
            Some(machine) => std::borrow::Cow::Owned(self.launcher.on_machine(
                Some(&machine),
                Arc::clone(&self.shared.terminals),
                self.shared.rail().get_machine().ok().flatten().as_deref(),
            )),
            None => std::borrow::Cow::Borrowed(&self.launcher),
        }
    }
}
