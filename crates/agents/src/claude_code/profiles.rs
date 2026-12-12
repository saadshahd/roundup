//! The tools and instructions each lean Role receives.

use super::Role;

/// LC1: a scout's tools; it reads, searches and saves memory; `Bash` searches a repository.
pub const SCOUT_TOOLS: &str = "Read,Grep,Glob,Write,Edit,Bash,ToolSearch,AskUserQuestion";

/// M2219 for a scout.
pub const SCOUT_TOOLS_NO_MCP: &str = "Read,Grep,Glob,Write,Edit,Bash,AskUserQuestion";

/// LC1: what a Role's child starts with, on top of the user's setup (LC2).
pub struct Profile {
    /// `--tools` with roundup's MCP server and without it; `None` is every tool the user's Claude Code settings enable (CC7); only a scout is limited.
    pub tools: Option<(&'static str, &'static str)>,
    /// The bundled plugins passed with `--plugin-dir`, by name (LC5, LC14).
    pub bundled_plugins: &'static [&'static str],
}

static DOOR: Profile = Profile {
    tools: None,
    // A41: a `/command` sent to a Door runs there.
    bundled_plugins: &[
        "hope",
        "hunch",
        "hold",
        "sound",
        "craft",
        "design",
        "structure",
        "roundup",
    ],
};

static SCOUT: Profile = Profile {
    tools: Some((SCOUT_TOOLS, SCOUT_TOOLS_NO_MCP)),
    bundled_plugins: &[
        "hope",
        "hunch",
        "hold",
        "sound",
        "craft",
        "design",
        "structure",
        "roundup",
    ],
};

static AGENT: Profile = Profile {
    tools: None,
    bundled_plugins: &[
        "hope",
        "hunch",
        "hold",
        "sound",
        "craft",
        "design",
        "structure",
        "roundup",
    ],
};

/// LC1: the one table of launch profiles, a row for each lean Role.
pub const PROFILES: [(Role, &Profile); 3] = [
    (Role::Door, &DOOR),
    (Role::Scout, &SCOUT),
    (Role::Agent, &AGENT),
];

/// LC1: `role`'s row.
pub fn profile(role: Role) -> &'static Profile {
    match role {
        Role::Door => &DOOR,
        Role::Scout => &SCOUT,
        Role::Agent => &AGENT,
    }
}
