use super::*;

impl Rail {
    pub(crate) fn set_later(&mut self, ids: &[String], later: bool) -> Result<bool, StoreError> {
        let tx = self.db.transaction()?;
        let nodes = load(&tx)?;
        let mut targets = Vec::with_capacity(ids.len());
        for wire in ids {
            let refuse =
                |why: &str| StoreError::invalid(format!("cannot move {wire} to Later: {why}"));
            let id = AgentId::parse(wire)
                .ok_or_else(|| refuse("it is neither an Agent nor a root item"))?;
            let node =
                find(&nodes, id).map_err(|_| refuse("it is neither an Agent nor a root item"))?;
            if node.parent.is_some() && node.kind() != NodeKind::Agent {
                return Err(refuse("it is neither an Agent nor a root item"));
            }
            targets.push(id);
        }
        let mut changed = false;
        for id in targets {
            changed |= tx.execute(
                "UPDATE nodes SET later = ?1 WHERE id = ?2 AND later <> ?1",
                params![later, id.get()],
            )? != 0;
        }
        tx.commit()?;
        Ok(changed)
    }
}
