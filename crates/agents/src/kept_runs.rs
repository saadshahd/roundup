use std::collections::HashMap;

use rpc::RpcError;

use crate::agent::{Agent, Facts, Slot};
use crate::id::AgentId;
use crate::rail::Rail;

pub(crate) fn kept_runs(rail: &Rail) -> Result<HashMap<AgentId, Agent>, RpcError> {
    let mut runs = HashMap::new();
    for (id, kept) in rail.kept_facts()? {
        match Facts::restored(&kept) {
            Ok(facts) => {
                let slot = Slot::Gone;
                runs.insert(id, Agent { slot, facts });
            }
            Err(err) => log::warn!("agents: {id}: kept facts unreadable: {err}"),
        }
    }
    Ok(runs)
}
