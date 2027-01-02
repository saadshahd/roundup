#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Actor {
    Connection,
    Caller,
    TerminalWriter,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Entry {
    Routed,
    Rail,
    Ping,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gate {
    None,
    UserOnly,
    UserOrAsker,
    Attested,
    RefTarget,
    Workstream,
    OwnWorkstream,
    Owner,
    Terminal,
    ChildRead,
    Show,
    Open,
    TerminalWrite,
    TerminalResize,
    RemoveSelection,
    RailRemove,
    SetVisibility,
    Spawn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum After {
    None,
    MessageSend,
    AgentSignal,
    PromptQueue,
    TodoCreate,
    PadCreate,
    RailRemove,
    PadDelete,
    PadPick,
    Spawn,
    TodoNotice,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Serial {
    No,
    Yes,
    Operation,
}

use contracts::{Inputs, agent_inputs};
use serde_json::Value;

pub(crate) fn agent_refs(method: &str, params: &Value) -> Vec<String> {
    let this = agent_inputs(method);
    let text = |key: &str| params.get(key).and_then(Value::as_str).map(str::to_owned);
    let list = |key: &str| -> Vec<String> {
        params
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    };
    let keys: &[&str] = match this {
        Inputs::Spawn => &["parent"],
        Inputs::Move => &["id", "parent"],
        Inputs::Id | Inputs::Remove if !method.starts_with("message.") => &["id"],
        Inputs::Hand | Inputs::Agent => &["agent"],
        Inputs::To => &["to"],
        Inputs::Maker => &["maker"],
        Inputs::Provenance => &["actor_id"],
        Inputs::Reader => &["reader"],
        _ => &[],
    };
    let mut refs: Vec<String> = keys.iter().filter_map(|key| text(key)).collect();
    match this {
        Inputs::Owner => match params.get("owner") {
            Some(Value::String(owner)) => refs.push(owner.clone()),
            Some(owner) if owner["kind"] == "agent" => {
                refs.extend(owner["id"].as_str().map(str::to_owned));
            }
            _ => {}
        },
        Inputs::Wake => refs.extend(list("ids")),
        Inputs::Clear => refs.extend(list("agents")),
        _ => {}
    }
    refs
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    pub(crate) actor: Actor,
    pub(crate) entry: Entry,
    pub(crate) gate: Gate,
    pub(crate) after: After,
    pub(crate) observed: bool,
    pub(crate) observes: bool,
    pub(crate) notice_after_reply: bool,
    pub(crate) serial: Serial,
    pub(crate) settles: bool,
    pub(crate) once: bool,
}

const PLAIN: Policy = Policy {
    actor: Actor::Connection,
    entry: Entry::Routed,
    gate: Gate::None,
    after: After::None,
    observed: false,
    observes: false,
    notice_after_reply: false,
    serial: Serial::No,
    settles: false,
    once: false,
};

pub(crate) fn open_to_unjoined(method: &str) -> bool {
    matches!(method, "share.join" | "share.knock" | "share.prove")
}

pub(crate) fn closes_terminal(method: &str) -> bool {
    method == "terminal.close"
}

pub(crate) fn queues_a_prompt(method: &str) -> bool {
    method == "agent.prompt"
}

pub(crate) fn leaves_group(method: &str) -> bool {
    matches!(method, "rail.move" | "rail.remove" | "agent.stop")
}

pub(crate) fn refused_while_stopping(method: &str, err: &rpc::RpcError) -> bool {
    method == "agent.signal"
        && (err.code == rpc::code::CONFLICT && err.message.ends_with(" is stopping")
            || err.code == rpc::code::NOT_FOUND
                && err.message.starts_with("not found: ")
                && err.message.ends_with(" has ended"))
}

pub(crate) fn links_pr(method: &str, params: &serde_json::Value) -> bool {
    matches!(method, "todo.create" | "todo.update")
        && params.get("pr").is_some_and(|pr| !pr.is_null())
}

pub(crate) fn read_pad_name(method: &str, params: &serde_json::Value) -> Option<String> {
    (method == "pad.read")
        .then(|| params.get("name").and_then(serde_json::Value::as_str))
        .flatten()
        .map(str::to_owned)
}

pub(crate) fn named_pad(method: &str, params: &serde_json::Value) -> Option<String> {
    const METHODS: [&str; 7] = [
        "pad.read",
        "pad.write",
        "pad.append",
        "pad.appendSection",
        "pad.move",
        "pad.delete",
        "pad.keep",
    ];
    METHODS
        .contains(&method)
        .then(|| params.get("name").and_then(serde_json::Value::as_str))
        .flatten()
        .map(str::to_owned)
}

pub(crate) fn create_pad_name(method: &str, params: &serde_json::Value) -> Option<String> {
    (method == "pad.create")
        .then(|| params.get("name").and_then(serde_json::Value::as_str))
        .flatten()
        .map(str::to_owned)
}

pub(crate) fn policy(method: &str) -> Option<&'static Policy> {
    TABLE
        .binary_search_by_key(&method, |row| row.0)
        .ok()
        .and_then(|at| TABLE.get(at))
        .map(|row| &row.1)
}

#[rustfmt::skip]
static TABLE: &[(&str, Policy)] = &[
    ("action.list", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.run", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.serve", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.userList", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.adopt", Policy { observes: true, ..PLAIN }),
    ("agent.adoptable", PLAIN),
    ("agent.brief", PLAIN),
    ("agent.callItADay", Policy { observes: true, ..PLAIN }),
    ("agent.callPaths", PLAIN),
    ("agent.changedFiles", PLAIN),
    ("agent.channelUp", PLAIN),
    ("agent.checkReport", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.commands", PLAIN),
    ("agent.compareFile", PLAIN),
    ("agent.context", PLAIN),
    ("agent.continueHere", PLAIN),
    ("agent.createMode", Policy { observes: true, ..PLAIN }),
    ("agent.digest", PLAIN),
    ("agent.discard", PLAIN),
    ("agent.extras", PLAIN),
    ("agent.extras_add", PLAIN),
    ("agent.fetchRemoteMain", PLAIN),
    ("agent.handoff", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.instructions", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.interrupt", Policy { actor: Actor::Caller, observed: true, ..PLAIN }),
    ("agent.land", PLAIN),
    ("agent.loads", PLAIN),
    ("agent.makeWorkstream", PLAIN),
    ("agent.move", PLAIN),
    ("agent.offshoot", Policy { observes: true, ..PLAIN }),
    ("agent.ownedChanges", PLAIN),
    ("agent.permissionAdvice", PLAIN),
    ("agent.pickUp", Policy { observes: true, ..PLAIN }),
    ("agent.postSpots", PLAIN),
    ("agent.printedCommands", PLAIN),
    ("agent.prompt", Policy { actor: Actor::Caller, after: After::PromptQueue, observed: true, once: true, ..PLAIN }),
    ("agent.remoteMain", PLAIN),
    ("agent.repeatScan", PLAIN),
    ("agent.restartMode", Policy { observes: true, ..PLAIN }),
    ("agent.resume", Policy { actor: Actor::Caller, observes: true, ..PLAIN }),
    ("agent.run", PLAIN),
    ("agent.runPrinted", PLAIN),
    ("agent.saveAsMode", PLAIN),
    ("agent.servers", PLAIN),
    ("agent.setModePrompt", Policy { observes: true, ..PLAIN }),
    ("agent.setOrder", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.setVisibility", Policy { actor: Actor::Caller, gate: Gate::SetVisibility, ..PLAIN }),
    ("agent.signal", Policy { after: After::AgentSignal, ..PLAIN }),
    ("agent.skills", PLAIN),
    ("agent.spawn", Policy { actor: Actor::Caller, gate: Gate::Spawn, after: After::Spawn, observes: true, ..PLAIN }),
    ("agent.spawnPrompt", PLAIN),
    ("agent.spots", PLAIN),
    ("agent.stop", Policy { actor: Actor::Caller, observed: true, ..PLAIN }),
    ("agent.wait_end", PLAIN),
    ("agent.wake", PLAIN),
    ("agent.worktreeState", PLAIN),
    ("api.describe", PLAIN),
    ("api.list", PLAIN),
    ("app.attest", Policy { settles: true, ..PLAIN }),
    ("ask.guess", PLAIN),
    ("ask.list", PLAIN),
    ("ask.pick", PLAIN),
    ("ask.place", PLAIN),
    ("ask.send", PLAIN),
    ("board.edit", Policy { gate: Gate::Workstream, serial: Serial::Yes, ..PLAIN }),
    ("board.library", PLAIN),
    ("board.presence", PLAIN),
    ("board.read", Policy { gate: Gate::OwnWorkstream, serial: Serial::Yes, ..PLAIN }),
    ("board.readLibrary", PLAIN),
    ("board.readPresence", Policy { gate: Gate::Workstream, ..PLAIN }),
    ("board.saveLibrary", PLAIN),
    ("config.read", Policy { actor: Actor::Caller, ..PLAIN }),
    ("daemon.busy", PLAIN),
    ("daemon.getNaming", Policy { actor: Actor::Caller, ..PLAIN }),
    ("daemon.getReporting", Policy { actor: Actor::Caller, ..PLAIN }),
    ("daemon.identify", Policy { settles: true, ..PLAIN }),
    ("daemon.methods", PLAIN),
    ("daemon.ping", Policy { entry: Entry::Ping, ..PLAIN }),
    ("daemon.setNaming", Policy { actor: Actor::Caller, ..PLAIN }),
    ("daemon.setReporting", Policy { actor: Actor::Caller, ..PLAIN }),
    ("data.fork", PLAIN),
    ("deliverable.get", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.list", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.move", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.publish", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.remove", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.resolve", Policy { actor: Actor::Caller, ..PLAIN }),
    ("engines.read", PLAIN),
    ("engines.setOn", PLAIN),
    ("engines.setOrder", PLAIN),
    ("engines.signIn", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("engines.status", PLAIN),
    ("events.subscribe", Policy { settles: true, ..PLAIN }),
    ("extension.approve", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.available", PLAIN),
    ("extension.capabilities", PLAIN),
    ("extension.install", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.list", PLAIN),
    ("extension.remove", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setOn", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setSecret", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setSetting", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.settings", PLAIN),
    ("extension.stage", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.update", Policy { gate: Gate::Attested, ..PLAIN }),
    ("feedback.check", PLAIN),
    ("feedback.draft", PLAIN),
    ("feedback.draftDiscard", PLAIN),
    ("feedback.draftDrop", PLAIN),
    ("feedback.draftGet", PLAIN),
    ("feedback.draftMerge", PLAIN),
    ("feedback.draftRestore", PLAIN),
    ("feedback.drafts", PLAIN),
    ("feedback.failed", PLAIN),
    ("feedback.send", PLAIN),
    ("github.branchRules", PLAIN),
    ("github.issueGet", PLAIN),
    ("github.prAutoMerge", PLAIN),
    ("github.prCreate", PLAIN),
    ("github.prGet", PLAIN),
    ("github.prReady", PLAIN),
    ("github.prSetBody", PLAIN),
    ("guard.refused", PLAIN),
    ("history.read", PLAIN),
    ("import.list", PLAIN),
    ("link.read", PLAIN),
    ("mac.load", PLAIN),
    ("machine.add", PLAIN),
    ("machine.install", PLAIN),
    ("machine.list", PLAIN),
    ("machine.remove", PLAIN),
    ("machine.sshHosts", PLAIN),
    ("machine.update", PLAIN),
    ("message.drop", PLAIN),
    ("message.dropUnsent", PLAIN),
    ("message.get", PLAIN),
    ("message.list", PLAIN),
    ("message.progress", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.reconcileWork", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.report", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.resumeWork", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.retryDelivery", PLAIN),
    ("message.send", Policy { after: After::MessageSend, once: true, ..PLAIN }),
    ("message.sendNow", PLAIN),
    ("message.stopHandover", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.takeUrgent", Policy { actor: Actor::Caller, ..PLAIN }),
    ("models.choose", PLAIN),
    ("models.list", PLAIN),
    ("pad.append", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.appendSection", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.archived", PLAIN),
    ("pad.cleared", PLAIN),
    ("pad.create", Policy { after: After::PadCreate, serial: Serial::Yes, ..PLAIN }),
    ("pad.delete", Policy { after: After::PadDelete, ..PLAIN }),
    ("pad.export", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.get", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.getDeletion", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.keep", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.list", PLAIN),
    ("pad.move", Policy { gate: Gate::Workstream, serial: Serial::Yes, ..PLAIN }),
    ("pad.need", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.pick", Policy { after: After::PadPick, serial: Serial::Yes, ..PLAIN }),
    ("pad.read", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.redoDelete", Policy { after: After::PadDelete, serial: Serial::Yes, ..PLAIN }),
    ("pad.rename", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.reorder", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.restore", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.setVisibility", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.write", Policy { serial: Serial::Yes, ..PLAIN }),
    ("panel.click", Policy { gate: Gate::Attested, ..PLAIN }),
    ("panel.read", PLAIN),
    ("phone.add", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.disconnect", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.hidden", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.list", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.looking", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.setHidden", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.setOn", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.signOut", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("phone.state", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("project.get", PLAIN),
    ("project.importCommit", PLAIN),
    ("project.importDiscover", PLAIN),
    ("project.map", PLAIN),
    ("project.open", Policy { actor: Actor::Caller, ..PLAIN }),
    ("project.prepareDirectory", PLAIN),
    ("project.rename", PLAIN),
    ("project.resources", PLAIN),
    ("project.setMachine", PLAIN),
    ("project.setMcp", PLAIN),
    ("project.setModels", PLAIN),
    ("project.setPrepared", PLAIN),
    ("project.setWorktrees", PLAIN),
    ("project.start", Policy { actor: Actor::Caller, ..PLAIN }),
    ("project.todoAssign", Policy { actor: Actor::Caller, ..PLAIN }),
    ("project.todoUpdate", Policy { actor: Actor::Caller, ..PLAIN }),
    ("provenance.history", PLAIN),
    ("provenance.touched", PLAIN),
    ("rail.createWorkstream", PLAIN),
    ("rail.deletion", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.group", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.move", PLAIN),
    ("rail.moveFromProject", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.moveToProject", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.redo", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.regenerateName", Policy { actor: Actor::Caller, observed: true, ..PLAIN }),
    ("rail.remove", Policy { actor: Actor::Caller, gate: Gate::RailRemove, after: After::RailRemove, observes: true, serial: Serial::Operation, ..PLAIN }),
    ("rail.removeSelection", Policy { actor: Actor::Caller, gate: Gate::RemoveSelection, ..PLAIN }),
    ("rail.rename", Policy { actor: Actor::Caller, observed: true, ..PLAIN }),
    ("rail.restore", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.setAlertLevel", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.setLater", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.setSettled", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.startDoor", Policy { observes: true, ..PLAIN }),
    ("rail.tokens", PLAIN),
    ("rail.tree", Policy { entry: Entry::Rail, ..PLAIN }),
    ("search.find", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("search.removedAgent", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.accept", Policy { actor: Actor::Caller, gate: Gate::Attested, ..PLAIN }),
    ("share.copy", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("share.deny", Policy { actor: Actor::Caller, gate: Gate::Attested, ..PLAIN }),
    ("share.edit", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("share.join", Policy { actor: Actor::Caller, gate: Gate::None, settles: true, ..PLAIN }),
    ("share.knock", Policy { actor: Actor::Caller, gate: Gate::None, ..PLAIN }),
    ("share.knocks", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.open", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("share.prove", Policy { actor: Actor::Caller, gate: Gate::None, ..PLAIN }),
    ("share.relay", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.remove", Policy { actor: Actor::Caller, gate: Gate::Attested, ..PLAIN }),
    ("share.revoke", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.setRelay", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.start", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.stop", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
    ("share.withdraw", Policy { gate: Gate::UserOnly, ..PLAIN }),
    ("shortcuts.export", PLAIN),
    ("terminal.catchUp", Policy { actor: Actor::Caller, ..PLAIN }),
    ("terminal.close", Policy { observed: true, gate: Gate::Terminal, ..PLAIN }),
    ("terminal.kill", Policy { observed: true, gate: Gate::Terminal, ..PLAIN }),
    ("terminal.list", PLAIN),
    ("terminal.measure", PLAIN),
    ("terminal.open", Policy { gate: Gate::Open, ..PLAIN }),
    ("terminal.output", Policy { settles: true, ..PLAIN }),
    ("terminal.read", Policy { gate: Gate::ChildRead, ..PLAIN }),
    ("terminal.resize", Policy { observed: true, gate: Gate::TerminalResize, ..PLAIN }),
    ("terminal.restartCore", PLAIN),
    ("terminal.scheme", Policy { gate: Gate::Attested, ..PLAIN }),
    ("terminal.screen", Policy { gate: Gate::ChildRead, ..PLAIN }),
    ("terminal.search", Policy { gate: Gate::ChildRead, ..PLAIN }),
    ("terminal.show", Policy { gate: Gate::Show, ..PLAIN }),
    ("terminal.snapshot", Policy { gate: Gate::ChildRead, ..PLAIN }),
    ("terminal.spawn", PLAIN),
    ("terminal.write", Policy { actor: Actor::TerminalWriter, gate: Gate::TerminalWrite, ..PLAIN }),
    ("todo.addRef", Policy { gate: Gate::RefTarget, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.answer", Policy { gate: Gate::UserOrAsker, after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.ask", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.assign", Policy { gate: Gate::Owner, after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.checkPr", Policy { observes: true, ..PLAIN }),
    ("todo.checkPrs", Policy { observes: true, ..PLAIN }),
    ("todo.comment", Policy { after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.comments", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.complete", Policy { after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.create", Policy { gate: Gate::Owner, after: After::TodoCreate, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.delete", Policy { actor: Actor::Caller, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.deletion", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("todo.get", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.getHistory", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.hand", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.list", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.listHanded", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.markCommentsRead", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.move", Policy { gate: Gate::Workstream, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.readHistory", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.redo", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("todo.refs", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.removeRef", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.reopen", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.reorder", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.restore", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("todo.setBlockers", Policy { after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.startWorkstream", Policy { observes: true, ..PLAIN }),
    ("todo.unread", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.update", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("workstream.clear_finished", Policy { observes: true, notice_after_reply: true, ..PLAIN }),
    ("workstream.dequeue", Policy { observes: true, ..PLAIN }),
    ("workstream.queue", Policy { observes: true, ..PLAIN }),
    ("workstream.setAuto", Policy { actor: Actor::Caller, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("workstream.startNow", Policy { observes: true, ..PLAIN }),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d9_method_policy_names_equal_the_contract_methods() {
        let names: Vec<&str> = TABLE.iter().map(|row| row.0).collect();
        assert_eq!(names, contracts::methods::method_names());
    }
}
