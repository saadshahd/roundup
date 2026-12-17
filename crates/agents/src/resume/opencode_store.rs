use super::*;
use std::path::PathBuf;

impl Agents {
    pub(super) fn opencode_store_session(
        rail: &mut rail::Rail,
        runs: &HashMap<AgentId, Agent>,
        id: &str,
    ) -> Result<Option<(String, String)>, RpcError> {
        let node = rail.node(crate::rail::agent_id(id)?)?;
        if node.engine().as_deref() != Some(crate::opencode::engine().0) {
            return Ok(None);
        }
        let cwd = match (node.worktree(), runs.slot(id)) {
            (Some(worktree), _) => PathBuf::from(worktree.path),
            (None, Some(Slot::Running(run))) => PathBuf::from(run.cwd()),
            _ => return Ok(None),
        };
        let Some(session) = crate::opencode::session_of(&|name| std::env::var_os(name), &cwd)
        else {
            return Ok(None);
        };
        let cwd = cwd.to_string_lossy().into_owned();
        rail.save_conversation(crate::rail::agent_id(id)?, &session, &cwd)?;
        Ok(Some((session, cwd)))
    }
}
