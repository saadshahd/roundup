//! Which of a method's params name an Agent or owner. The one table: the Daemon resolves these
//! params, and a tool that offers one says how to name it (U4593).

/// The reference fields of a method's params that name an Agent by selector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Inputs {
    None,
    StartDoor,
    Wake,
    Provenance,
    Spawn,
    Move,
    Id,
    Remove,
    Hand,
    To,
    RouteSet,
    Maker,
    Reader,
    Agent,
    Owner,
    Rewind,
    Clear,
}

impl Inputs {
    /// The params that name an Agent or owner. `StartDoor`'s `id` is a Workstream, its Door's id.
    pub fn params(self) -> &'static [&'static str] {
        match self {
            Inputs::None => &[],
            Inputs::StartDoor | Inputs::Id | Inputs::Remove => &["id"],
            Inputs::Wake => &["ids"],
            Inputs::Provenance => &["actor_id"],
            Inputs::Spawn => &["parent"],
            Inputs::Move => &["id", "parent"],
            Inputs::Hand | Inputs::Agent => &["agent"],
            Inputs::To => &["to"],
            Inputs::RouteSet => &["from", "to"],
            Inputs::Maker => &["maker"],
            Inputs::Reader => &["reader"],
            Inputs::Owner => &["owner"],
            Inputs::Rewind => &["turns"],
            Inputs::Clear => &["agents"],
        }
    }
}

/// The [`Inputs`] of a method; a method not named here takes no Agent or owner.
pub fn agent_inputs(method: &str) -> Inputs {
    match method {
        "agent.brief"
        | "agent.callPaths"
        | "agent.changedFiles"
        | "agent.channelUp"
        | "agent.commands"
        | "agent.compareFile"
        | "agent.context"
        | "agent.continueHere"
        | "agent.digest"
        | "agent.dir"
        | "agent.discard"
        | "agent.extras_add"
        | "agent.fetchRemoteMain"
        | "agent.instructions"
        | "agent.interrupt"
        | "agent.land"
        | "agent.links"
        | "agent.made"
        | "agent.makeWorkstream"
        | "agent.move"
        | "agent.offshoot"
        | "agent.ownedChanges"
        | "agent.permissionAdvice"
        | "agent.pickUp"
        | "agent.postSpots"
        | "agent.printedCommands"
        | "agent.prompt"
        | "agent.remoteMain"
        | "agent.repeatScan"
        | "agent.restartMode"
        | "agent.resume"
        | "agent.run"
        | "agent.runPrinted"
        | "agent.saveAsMode"
        | "agent.setModePrompt"
        | "agent.setModel"
        | "agent.setOrder"
        | "agent.setVisibility"
        | "agent.signal"
        | "agent.skills"
        | "agent.spawnPrompt"
        | "agent.spots"
        | "agent.stop"
        | "agent.worktreeState"
        | "message.acceptResult"
        | "message.progress"
        | "message.reconcileWork"
        | "message.report"
        | "message.resolveResult"
        | "message.resumeWork"
        | "message.verifyResult"
        | "rail.rename" => Inputs::Id,
        "agent.checkReport" | "project.importCommit" | "project.importDiscover" => Inputs::Agent,
        "agent.spawn" => Inputs::Spawn,
        "agent.wake" => Inputs::Wake,
        "deliverable.list" => Inputs::Maker,
        "message.list" | "message.send" => Inputs::To,
        "provenance.touched" => Inputs::Provenance,
        "rail.move" => Inputs::Move,
        "rail.remove" => Inputs::Remove,
        "rail.startDoor" => Inputs::StartDoor,
        "route.set" => Inputs::RouteSet,
        "terminal.read" => Inputs::Reader,
        "todo.assign" | "todo.create" | "todo.list" => Inputs::Owner,
        "todo.hand" => Inputs::Hand,
        "workstream.clear_finished" => Inputs::Clear,
        "workstream.rewind" => Inputs::Rewind,
        _ => Inputs::None,
    }
}
