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
        | "agent.wait_end"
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
