use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One Machine as herdr-core lists it: its `name`, and the rest of what the core sent."
)]
pub struct Machine {
    pub name: String,
    #[schemars(description = "Every other field of herdr-core's entry, kept as the core sent it.")]
    #[serde(default)]
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub details: serde_json::Value,
    #[schemars(
        description = "MC15: whether roundup's ssh to this Machine answers; absent before it has tried."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub reachable: Option<bool>,
    #[schemars(
        description = "MC26: whether no bridge to this Machine is up, for its Agents' rows to show; absent when\nthe Daemon holds none for it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub away: Option<bool>,
    #[schemars(
        description = "MC75: whether this Machine's herdr-core is older than this Mac's; absent when either\nversion is unknown or the Machine is offline."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub outdated: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "MC74: `machine.list`'s reply: the Machines herdr-core lists, and the version of the core the\nDaemon is connected to, for the page's **This computer** row."
)]
pub struct MachineList {
    pub machines: Vec<Machine>,
    #[schemars(description = "The `hello.version` of the Daemon's core connection.")]
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`machine.add`: the ssh name of the machine to add.")]
pub struct AddParams {
    #[schemars(description = "An ssh name, as `ssh <name>` takes it.")]
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`machine.remove`: the name of the listed machine herdr-core forgets (MC71)."
)]
pub struct RemoveParams {
    #[schemars(description = "A name `machine.list` gave; This Mac's own name is refused.")]
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`machine.update`: the name of the listed machine whose herdr-core the CLI updates (MC72)."
)]
pub struct UpdateParams {
    #[schemars(description = "A name `machine.list` gave; This Mac's own name is refused.")]
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`machine.install`: the ssh name of the machine whose herdr-core is installed (MC86)."
)]
pub struct InstallParams {
    #[schemars(description = "An ssh name, as `ssh <name>` takes it.")]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`machine.install`'s reply: what `herdr-core --version` printed on the machine (MC86)."
)]
pub struct Installed {
    pub version: String,
}
