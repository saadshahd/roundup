//! EP5: what the Host grants, read from the Mac's record, and the owner's approval that writes it.

use contracts::extension::{ApproveParams, Capability, ExtensionCapabilities};
use rpc::RpcError;

use super::{Host, approvals};

impl Host {
    /// EP5: `service` on declaration; the rest only when the owner approved that capability for
    /// this folder under this name (HU85).
    pub(super) fn granted(&self, folder: &str, name: &str, uses: &[Capability]) -> Vec<Capability> {
        let approved = self.approvals.approved_uses(folder, name);
        uses.iter()
            .copied()
            .filter(|capability| {
                *capability == Capability::Service || approved.contains(capability)
            })
            .collect()
    }

    /// What waits on the owner; on a switch row, only what the set approved for this name lacks.
    pub(super) fn added(
        &self,
        folder: &str,
        name: &str,
        uses: &[Capability],
        granted: &[Capability],
        switch: bool,
    ) -> Vec<Capability> {
        let before = if switch {
            self.approvals.approved_uses(folder, name)
        } else {
            Vec::new()
        };
        approvals::waiting(uses, granted)
            .into_iter()
            .filter(|capability| !before.contains(capability))
            .collect()
    }

    /// EP5: the owner's approval of what the App's prompt showed. The Extension reloads, so its
    /// `hello` states what it is now granted.
    pub(crate) fn approve(&self, p: ApproveParams) -> Result<(), RpcError> {
        let mut uses = p.uses;
        uses.sort();
        uses.dedup();
        {
            let mut state = self.state.lock();
            let shown = state.loaded.get(&p.dir).filter(|loaded| {
                loaded.name == p.name
                    && (loaded.uses == uses
                        || approvals::waiting(&loaded.uses, &loaded.granted) == uses
                        || self.added(
                            &p.dir,
                            &loaded.name,
                            &loaded.uses,
                            &loaded.granted,
                            loaded.switch(),
                        ) == uses)
            });
            let Some(shown) = shown else {
                return Err(RpcError::conflict(format!(
                    "{} no longer asks for exactly these capabilities under this name; read extension.capabilities again",
                    p.dir
                )));
            };
            let asked = shown.uses.clone();
            self.approvals
                .record(&p.dir, &p.name, &asked)
                .map_err(RpcError::internal)?;
            if let Some(loaded) = state.loaded.get_mut(&p.dir) {
                loaded.fingerprint.clear();
            }
        }
        if let Some(daemon) = self.daemon.lock().upgrade() {
            tokio::spawn(async move { daemon.extensions.scan(&daemon).await });
        }
        Ok(())
    }

    /// EP5: each Extension's asked, granted and waiting capabilities, by what the Mac's record
    /// holds now. What is listed granted is what the Extension holds; one loaded before another
    /// Daemon's approval reloads granted at once. On a switch row, a later version's
    /// waiting is what it adds to the set approved for its name.
    pub(crate) fn capabilities(&self) -> Vec<ExtensionCapabilities> {
        let known: Vec<_> = self
            .state
            .lock()
            .loaded
            .iter()
            .map(|(folder, loaded)| {
                (
                    folder.clone(),
                    loaded.name.clone(),
                    loaded.uses.clone(),
                    loaded.granted.clone(),
                    loaded.switch(),
                )
            })
            .collect();
        let mut stale = false;
        let listed = known
            .into_iter()
            .map(|(dir, name, asked, granted, switch)| {
                stale |= self.granted(&dir, &name, &asked) != granted;
                ExtensionCapabilities {
                    waiting: self.added(&dir, &name, &asked, &granted, switch),
                    dir,
                    name,
                    asked,
                    granted,
                    switch,
                }
            })
            .collect();
        if stale && let Some(daemon) = self.daemon.lock().upgrade() {
            tokio::spawn(async move { daemon.extensions.scan(&daemon).await });
        }
        listed
    }
}
