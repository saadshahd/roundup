use super::*;
use std::path::PathBuf;

impl Agents {
    pub(crate) fn opencode_store_lookup_cwd(
        door: &contracts::agent::DoorFacts,
        running_cwd: Option<&str>,
    ) -> Option<(String, String)> {
        if door.engine.as_deref() != Some(crate::opencode::engine().0) {
            return None;
        }
        let cwd = match (door.worktree.as_ref(), running_cwd) {
            (Some(worktree), _) => PathBuf::from(&worktree.path),
            (None, Some(cwd)) => PathBuf::from(cwd),
            _ => return None,
        };
        let session = crate::opencode::session_of(&|name| std::env::var_os(name), &cwd)?;
        Some((session, cwd.to_string_lossy().into_owned()))
    }

    pub(crate) fn opencode_store_lookup(
        door: &contracts::agent::DoorFacts,
        runs: &HashMap<AgentId, Agent>,
        id: &str,
    ) -> Option<(String, String)> {
        let running_cwd = match runs.slot(id) {
            Some(Slot::Running(run)) => Some(run.cwd()),
            _ => None,
        };
        Self::opencode_store_lookup_cwd(door, running_cwd)
    }

    pub(super) fn opencode_store_session(
        rail: &mut rail::Rail,
        runs: &HashMap<AgentId, Agent>,
        id: &str,
    ) -> Result<Option<(String, String)>, RpcError> {
        let node = rail.node(crate::rail::agent_id(id)?)?;
        let Some((session, cwd)) = Self::opencode_store_lookup(
            node.door()
                .ok_or_else(|| RpcError::conflict("not a Door"))?,
            runs,
            id,
        ) else {
            return Ok(None);
        };
        rail.save_conversation(crate::rail::agent_id(id)?, &session, &cwd)?;
        Ok(Some((session, cwd)))
    }
}
