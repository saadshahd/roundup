//! E1: Claude Code's own lines of the Brief. The engine-neutral text (`crate::brief`) names no
//! vendor's tool, so what only Claude Code has is added here, after it (P4).

use crate::brief::{self, Role};

/// What the neutral Brief calls "your own question tool", "your own subagent tool" and "your
/// shell" are these tools in Claude Code.
const TOOLS: &str = "\
## Claude Code

Your question tool is `AskUserQuestion`, your subagent tool is `Agent` and your shell tool is `Bash`; never start an Agent by running `claude` in your shell.
";

/// Claude Code defers the tools of an MCP server until they are searched for.
const DEFERRED: &str = "\
The `roundup` MCP server's tools are deferred: load each before its first call with `ToolSearch` and the query `select:mcp__roundup__<name>,…`, naming every tool you need in one call.
";

/// E9: the Brief text for `role` in Claude Code, the same bytes for every Agent of it.
pub(super) fn text(role: Role, mcp: bool) -> String {
    let mut text = brief::text(role, mcp);
    text.push('\n');
    text.push_str(TOOLS);
    if mcp {
        text.push_str(DEFERRED);
    }
    text
}
