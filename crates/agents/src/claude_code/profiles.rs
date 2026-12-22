use super::Role;

pub const SCOUT_TOOLS: &str = "Read,Grep,Glob,Write,Edit,Bash,ToolSearch,AskUserQuestion";

pub const SCOUT_TOOLS_NO_MCP: &str = "Read,Grep,Glob,Write,Edit,Bash,AskUserQuestion";

pub struct Profile {
    /// `None` is every tool the user's settings enable.
    pub tools: Option<(&'static str, &'static str)>,
    pub bundled_plugins: &'static [&'static str],
}

static DOOR: Profile = Profile {
    tools: None,
    bundled_plugins: &[
        "hope",
        "hunch",
        "hold",
        "sound",
        "structure",
        "craft",
        "design",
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
        "structure",
        "craft",
        "design",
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
        "structure",
        "craft",
        "design",
        "roundup",
    ],
};

pub const PROFILES: [(Role, &Profile); 3] = [
    (Role::Door, &DOOR),
    (Role::Scout, &SCOUT),
    (Role::Agent, &AGENT),
];

pub fn profile(role: Role) -> &'static Profile {
    match role {
        Role::Door => &DOOR,
        Role::Scout => &SCOUT,
        Role::Agent => &AGENT,
    }
}
