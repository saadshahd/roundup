use contracts::extension::{ApproveParams, Capability, ExtensionCapabilities};
use rpc::RpcError;

use super::{Host, approvals};

impl Host {
    pub(super) fn granted(&self, folder: &str, name: &str, uses: &[Capability]) -> Vec<Capability> {
        let approved = self.approvals.approved_uses(folder, name);
        uses.iter()
            .copied()
            .filter(|capability| {
                *capability == Capability::Service || approved.contains(capability)
            })
            .collect()
    }

    pub(super) fn added(
        &self,
        folder: &str,
        name: &str,
        uses: &[Capability],
        granted: &[Capability],
    ) -> Vec<Capability> {
        let before = self.approvals.approved_uses(folder, name);
        approvals::waiting(uses, granted)
            .into_iter()
            .filter(|capability| !before.contains(capability))
            .collect()
    }

    pub(crate) fn approve(&self, p: ApproveParams) -> Result<(), RpcError> {
        let mut uses = p.uses;
        uses.sort();
        uses.dedup();
        {
            let state = self.state.lock();
            let shown = state.loaded.get(&p.dir).filter(|loaded| {
                loaded.name == p.name
                    && (loaded.uses == uses
                        || approvals::waiting(&loaded.uses, &loaded.granted) == uses
                        || self.added(&p.dir, &loaded.name, &loaded.uses, &loaded.granted) == uses)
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
        }
        if let Ok(daemon) = self.daemon() {
            self.rescan(daemon, &p.dir);
        }
        Ok(())
    }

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
                )
            })
            .collect();
        let mut stale = false;
        let listed = known
            .into_iter()
            .map(|(dir, name, asked, granted)| {
                stale |= self.granted(&dir, &name, &asked) != granted;
                ExtensionCapabilities {
                    waiting: self.added(&dir, &name, &asked, &granted),
                    dir,
                    name,
                    asked,
                    granted,
                }
            })
            .collect();
        if stale && let Some(daemon) = self.daemon.lock().upgrade() {
            tokio::spawn(async move { daemon.extensions.scan(&daemon).await });
        }
        listed
    }
}
