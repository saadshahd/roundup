use super::*;

impl Messages {
    pub async fn reserve_retirement(&self, agent: &str, key: &str) -> Result<(), Error> {
        if key.is_empty() {
            return Err(Error::invalid_params("empty retirement key"));
        }
        let _delivery = self.inner.delivery.write().await;
        if let Some((previous, _)) = self.store()?.retirement(agent)? {
            return if previous == key {
                Ok(())
            } else {
                Err(Error::conflict("another retirement reserved this receiver"))
            };
        }
        let nodes = load_rail_nodes(&self.inner).await?;
        let node = nodes
            .iter()
            .find(|n| n.id == agent)
            .ok_or_else(|| Error::not_found(agent))?;
        let mut store = self.store()?;
        accept_reservation(&self.inner, &mut store, node)?;
        (self.inner.fault)("reserve_retirement")?;
        store.atomically(|s| s.reserve_retirement(agent, key))
    }

    pub async fn complete_retirement(&self, agent: &str, key: &str) -> Result<(), Error> {
        let _delivery = self.inner.delivery.write().await;
        let (previous, completed) = self
            .store()?
            .retirement(agent)?
            .ok_or_else(|| Error::conflict("retirement not reserved"))?;
        if previous != key {
            return Err(Error::conflict("another retirement reserved this receiver"));
        }
        if completed {
            return Ok(());
        }
        if load_rail_nodes(&self.inner)
            .await?
            .iter()
            .any(|n| n.id == agent)
        {
            return Err(Error::conflict("retiring Agent still on the Rail"));
        }
        (self.inner.fault)("complete_retirement")?;
        self.store()?.complete_retirement(agent, key)
    }
}
