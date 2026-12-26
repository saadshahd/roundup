use super::*;

impl Agents {
    pub fn fact_is_stale(&self, door: &str, body: &str) -> bool {
        let Ok(tree) = self.tree() else {
            return false;
        };
        let (prefix, tail, ended) = if body.starts_with("[ended] ") {
            ("[ended] ", " ended ", true)
        } else if body.starts_with("[stalled] ") {
            ("[stalled] ", " is working", false)
        } else {
            return false;
        };
        let named = |node: &&RailNode| {
            node.parent.as_deref() == Some(door)
                && body
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.strip_prefix(node.name.as_str()))
                    .is_some_and(|rest| rest.starts_with(tail))
        };
        let mut children = tree.iter().filter(named).peekable();
        children.peek().is_some()
            && children.all(|child| {
                if ended {
                    self.is_working(&child.id)
                } else {
                    !self.is_stalled(&child.id, STALL_MS)
                }
            })
    }
}
