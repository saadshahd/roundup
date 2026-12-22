//! The one table of what the Daemon does for each method: whose identity it runs under, which
//! guard precedes it, which effect follows it and how Auto serializes it. Every reader calls
//! `policy`; no other file compares a method name. A name missing here is METHOD_NOT_FOUND.

/// Whose identity a request runs under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Actor {
    /// The connection's own.
    Connection,
    /// The caller's process identity (`action_actor`), settled by the wire reader (Z6395a).
    Caller,
    /// A Terminal writer's: only an Agent process changes the identity.
    TerminalWriter,
}

/// A method the router answers without `route_inner`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Entry {
    Routed,
    Rail,
    Ping,
}

/// The guard that runs before the module is called, or the handler that replaces the call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gate {
    None,
    UserOnly,
    /// HU102: the user, or the Extension that asked the Todo's open question.
    UserOrAsker,
    /// EP1: only a connection that sent the start's secret to `app.attest`.
    Attested,
    RefTarget,
    Workstream,
    Owner,
    /// M13: a Terminal an Agent may read.
    Terminal,
    /// M13 for a Door's read of a child's Terminal.
    ChildRead,
    Show,
    Open,
    RouteSet,
    TerminalWrite,
    /// PH4: the App's size for a Terminal a phone may have open.
    TerminalResize,
    RemoveSelection,
    RailRemove,
    SetVisibility,
    Spawn,
}

/// The effect that follows a call.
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
    /// A7494a: a `mode` spawn starts the Mode it saved.
    Spawn,
    /// HU5: an Extension hears the `taken` or `answered` the call caused.
    TodoNotice,
}

/// Whether Auto's gate serializes the call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Serial {
    No,
    Yes,
    /// Only a retained removal, which names an `operation`.
    Operation,
}

/// The reference fields of the params that name an Agent by selector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Inputs {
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

use serde_json::Value;

impl Inputs {
    pub(crate) fn agent_refs(self, method: &str, params: &Value) -> Vec<String> {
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
        let keys: &[&str] = match self {
            Inputs::Spawn => &["parent"],
            Inputs::Move => &["id", "parent"],
            Inputs::Id | Inputs::Remove if !method.starts_with("message.") => &["id"],
            Inputs::Hand | Inputs::Agent => &["agent"],
            Inputs::To => &["to"],
            Inputs::RouteSet => &["from", "to"],
            Inputs::Maker => &["maker"],
            Inputs::Provenance => &["actor_id"],
            Inputs::Reader => &["reader"],
            _ => &[],
        };
        let mut refs: Vec<String> = keys.iter().filter_map(|key| text(key)).collect();
        match self {
            Inputs::Owner => match params.get("owner") {
                Some(Value::String(owner)) => refs.push(owner.clone()),
                Some(owner) if owner["kind"] == "agent" => {
                    refs.extend(owner["id"].as_str().map(str::to_owned));
                }
                _ => {}
            },
            Inputs::Wake => refs.extend(list("ids")),
            Inputs::Clear => refs.extend(list("agents")),
            Inputs::Rewind => refs.extend(
                params
                    .get("turns")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|turn| turn.get("agent")?.as_str().map(str::to_owned)),
            ),
            _ => {}
        }
        refs
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    pub(crate) actor: Actor,
    pub(crate) entry: Entry,
    pub(crate) gate: Gate,
    pub(crate) after: After,
    pub(crate) inputs: Inputs,
    /// A call that can stop at the prompt-effect observer when an Agent makes it.
    pub(crate) observed: bool,
    /// Auto tells its notices after the call.
    pub(crate) observes: bool,
    pub(crate) serial: Serial,
    /// The wire reader dispatches it before it reads the next request.
    pub(crate) settles: bool,
    pub(crate) once: bool,
}

const PLAIN: Policy = Policy {
    actor: Actor::Connection,
    entry: Entry::Routed,
    gate: Gate::None,
    after: After::None,
    inputs: Inputs::None,
    observed: false,
    observes: false,
    serial: Serial::No,
    settles: false,
    once: false,
};

/// Whether a person who has not joined yet may call `method`.
pub(crate) fn open_to_unjoined(method: &str) -> bool {
    matches!(method, "share.join" | "share.knock" | "share.prove")
}

pub(crate) fn closes_terminal(method: &str) -> bool {
    method == "terminal.close"
}

pub(crate) fn refused_while_stopping(method: &str, err: &rpc::RpcError) -> bool {
    method == "agent.signal"
        && (err.code == rpc::code::CONFLICT && err.message.ends_with(" is stopping")
            || err.code == rpc::code::NOT_FOUND
                && err.message.starts_with("not found: ")
                && err.message.ends_with(" has ended"))
}

pub(crate) fn read_pad_name(method: &str, params: &serde_json::Value) -> Option<String> {
    (method == "pad.read")
        .then(|| params.get("name").and_then(serde_json::Value::as_str))
        .flatten()
        .map(str::to_owned)
}

/// The row of `method`, or `None` for a name the Daemon does not serve.
pub(crate) fn policy(method: &str) -> Option<&'static Policy> {
    TABLE
        .binary_search_by_key(&method, |row| row.0)
        .ok()
        .and_then(|at| TABLE.get(at))
        .map(|row| &row.1)
}

/// Sorted by name, one row per method.
#[rustfmt::skip]
static TABLE: &[(&str, Policy)] = &[
    ("action.list", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.run", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.serve", Policy { actor: Actor::Caller, ..PLAIN }),
    ("action.userList", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.adopt", Policy { observes: true, ..PLAIN }),
    ("agent.adoptable", PLAIN),
    ("agent.brief", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.callItADay", Policy { observes: true, ..PLAIN }),
    ("agent.callPaths", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.changedFiles", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.channelUp", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.checkReport", Policy { actor: Actor::Caller, inputs: Inputs::Agent, ..PLAIN }),
    ("agent.commands", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.compareFile", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.context", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.continueHere", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.createMode", Policy { observes: true, ..PLAIN }),
    ("agent.digest", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.dir", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.discard", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.extras", PLAIN),
    ("agent.extras_add", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.fetchRemoteMain", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.handoff", Policy { actor: Actor::Caller, ..PLAIN }),
    ("agent.instructions", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("agent.interrupt", Policy { actor: Actor::Caller, observed: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.land", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.links", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.linksHeader", PLAIN),
    ("agent.made", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.makeWorkstream", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.move", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.offshoot", Policy { observes: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.ownedChanges", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.permissionAdvice", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.pickUp", Policy { observes: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.postSpots", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.printedCommands", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.prompt", Policy { actor: Actor::Caller, after: After::PromptQueue, observed: true, inputs: Inputs::Id, once: true, ..PLAIN }),
    ("agent.remoteMain", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.repeatScan", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.restartMode", Policy { observes: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.resume", Policy { actor: Actor::Caller, observes: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.run", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.runPrinted", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.saveAsMode", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.setModePrompt", Policy { observes: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.setModel", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.setOrder", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("agent.setVisibility", Policy { actor: Actor::Caller, gate: Gate::SetVisibility, inputs: Inputs::Id, ..PLAIN }),
    ("agent.signal", Policy { after: After::AgentSignal, inputs: Inputs::Id, ..PLAIN }),
    ("agent.skills", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.spawn", Policy { actor: Actor::Caller, gate: Gate::Spawn, after: After::Spawn, observes: true, inputs: Inputs::Spawn, ..PLAIN }),
    ("agent.spawnPrompt", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.spots", Policy { inputs: Inputs::Id, ..PLAIN }),
    ("agent.stop", Policy { actor: Actor::Caller, observed: true, inputs: Inputs::Id, ..PLAIN }),
    ("agent.wake", Policy { inputs: Inputs::Wake, ..PLAIN }),
    ("agent.worktreeState", Policy { inputs: Inputs::Id, ..PLAIN }),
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
    ("board.read", Policy { gate: Gate::Workstream, serial: Serial::Yes, ..PLAIN }),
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
    ("deliverable.list", Policy { actor: Actor::Caller, inputs: Inputs::Maker, ..PLAIN }),
    ("deliverable.move", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.publish", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.remove", Policy { actor: Actor::Caller, ..PLAIN }),
    ("deliverable.resolve", Policy { actor: Actor::Caller, ..PLAIN }),
    ("engines.read", PLAIN),
    ("engines.setOn", PLAIN),
    ("engines.status", PLAIN),
    ("events.subscribe", Policy { settles: true, ..PLAIN }),
    ("extension.approve", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.available", PLAIN),
    ("extension.capabilities", PLAIN),
    ("extension.install", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.list", PLAIN),
    ("extension.remove", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.restart", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setOn", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setSecret", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.setSetting", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.settings", PLAIN),
    ("extension.stage", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.start", Policy { gate: Gate::Attested, ..PLAIN }),
    ("extension.stop", Policy { gate: Gate::Attested, ..PLAIN }),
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
    ("import.list", PLAIN),
    ("link.read", PLAIN),
    ("machine.add", PLAIN),
    ("machine.install", PLAIN),
    ("machine.list", PLAIN),
    ("machine.remove", PLAIN),
    ("machine.sshHosts", PLAIN),
    ("machine.update", PLAIN),
    ("message.acceptResult", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.drop", PLAIN),
    ("message.dropUnsent", PLAIN),
    ("message.get", PLAIN),
    ("message.list", Policy { inputs: Inputs::To, ..PLAIN }),
    ("message.progress", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.reconcileWork", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.report", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.resolveResult", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.resumeWork", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("message.retryDelivery", PLAIN),
    ("message.send", Policy { after: After::MessageSend, inputs: Inputs::To, once: true, ..PLAIN }),
    ("message.sendNow", PLAIN),
    ("message.stopHandover", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.takeUrgent", Policy { actor: Actor::Caller, ..PLAIN }),
    ("message.verifyResult", Policy { actor: Actor::Caller, inputs: Inputs::Id, ..PLAIN }),
    ("models.list", PLAIN),
    ("pad.append", Policy { serial: Serial::Yes, ..PLAIN }),
    ("pad.appendSection", Policy { serial: Serial::Yes, ..PLAIN }),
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
    ("pad.setStorage", Policy { serial: Serial::Yes, ..PLAIN }),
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
    ("project.importCommit", Policy { inputs: Inputs::Agent, ..PLAIN }),
    ("project.importDiscover", Policy { inputs: Inputs::Agent, ..PLAIN }),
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
    ("provenance.touched", Policy { inputs: Inputs::Provenance, ..PLAIN }),
    ("rail.createWorkstream", PLAIN),
    ("rail.deletion", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.group", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.move", Policy { inputs: Inputs::Move, ..PLAIN }),
    ("rail.moveFromProject", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.moveToProject", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.redo", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.remove", Policy { actor: Actor::Caller, gate: Gate::RailRemove, after: After::RailRemove, observes: true, serial: Serial::Operation, inputs: Inputs::Remove, ..PLAIN }),
    ("rail.removeSelection", Policy { actor: Actor::Caller, gate: Gate::RemoveSelection, ..PLAIN }),
    ("rail.rename", Policy { actor: Actor::Caller, observed: true, inputs: Inputs::Id, ..PLAIN }),
    ("rail.restore", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("rail.setAlertLevel", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.setLater", Policy { actor: Actor::Caller, ..PLAIN }),
    ("rail.startDoor", Policy { observes: true, inputs: Inputs::StartDoor, ..PLAIN }),
    ("rail.tree", Policy { entry: Entry::Rail, ..PLAIN }),
    ("route.list", PLAIN),
    ("route.set", Policy { gate: Gate::RouteSet, inputs: Inputs::RouteSet, ..PLAIN }),
    ("search.find", Policy { actor: Actor::Caller, gate: Gate::UserOnly, ..PLAIN }),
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
    ("terminal.outputStop", Policy { settles: true, ..PLAIN }),
    ("terminal.read", Policy { gate: Gate::ChildRead, inputs: Inputs::Reader, ..PLAIN }),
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
    ("todo.assign", Policy { gate: Gate::Owner, after: After::TodoNotice, observes: true, serial: Serial::Yes, inputs: Inputs::Owner, ..PLAIN }),
    ("todo.checkPr", Policy { observes: true, ..PLAIN }),
    ("todo.checkPrs", Policy { observes: true, ..PLAIN }),
    ("todo.comment", Policy { after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.comments", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.complete", Policy { after: After::TodoNotice, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.create", Policy { gate: Gate::Owner, after: After::TodoCreate, observes: true, serial: Serial::Yes, inputs: Inputs::Owner, ..PLAIN }),
    ("todo.delete", Policy { actor: Actor::Caller, observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.deletion", Policy { actor: Actor::Caller, serial: Serial::Yes, ..PLAIN }),
    ("todo.get", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.getHistory", Policy { observes: true, serial: Serial::Yes, ..PLAIN }),
    ("todo.hand", Policy { observes: true, serial: Serial::Yes, inputs: Inputs::Hand, ..PLAIN }),
    ("todo.list", Policy { observes: true, serial: Serial::Yes, inputs: Inputs::Owner, ..PLAIN }),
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
    ("workstream.clear_finished", Policy { observes: true, inputs: Inputs::Clear, ..PLAIN }),
    ("workstream.dequeue", Policy { observes: true, ..PLAIN }),
    ("workstream.queue", Policy { observes: true, ..PLAIN }),
    ("workstream.rewind", Policy { observes: true, inputs: Inputs::Rewind, ..PLAIN }),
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
