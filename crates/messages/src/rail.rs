//! How Messages read the Rail: typed from the Rail itself once the Daemon hands it over, else
//! through the `rail.tree` method of the agents module.
use super::*;

impl Messages {
    /// Read the Rail from `rail` from now on, with no JSON encode and decode per read.
    pub fn set_rail(&self, rail: Arc<dyn agents::RailRead>) {
        let _ = self.inner.rail.set(rail);
    }
}

pub(super) async fn load_rail_nodes(inner: &Inner) -> Result<Vec<RailNode>, Error> {
    if let Some(rail) = inner.rail.get() {
        return Ok(rail.tree()?);
    }
    let ctx = Ctx {
        actor: Actor::daemon(),
        bus: inner.bus.clone(),
        touches: Arc::clone(&inner.touches),
    };
    let tree = inner.agents.call(&ctx, "rail.tree", Value::Null).await?;
    serde_json::from_value(tree).map_err(Error::internal)
}

pub(super) async fn observe_rail_nodes(inner: &Inner) -> Result<Vec<RailNode>, Error> {
    let nodes = load_rail_nodes(inner).await?;
    record_sender_names(inner, &nodes)?;
    Ok(nodes)
}

fn record_sender_names(inner: &Inner, nodes: &[RailNode]) -> Result<(), Error> {
    let mut store = lock(&inner.store);
    store.atomically(|store| {
        for node in nodes {
            store.record_sender_name(&node.id, &node.name)?;
        }
        Ok(())
    })
}
