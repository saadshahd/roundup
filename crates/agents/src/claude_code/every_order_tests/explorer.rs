use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;

use super::super::background::{Background, POLL_MS, Process};
use super::super::*;
use super::world::{Act, Limits, SPIN, Sent, World};

const START: i64 = 1_000_000_000;
const SETTLE_SECONDS: i64 = 4;
const ROOT: u32 = 1;
const KINDS: [Kind; 5] = [
    Kind::Working,
    Kind::NeedsYou,
    Kind::Idle,
    Kind::Error,
    Kind::Done,
];

/// Everything in `ClaudeCode` that can decide a later Status, with times as ages.
/// `freeze` names every field, so a new one does not compile until it is placed here.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Frozen {
    status: Option<(usize, String)>,
    ending: u8,
    after_pre_tool_use: bool,
    star_parked: Option<i64>,
    spinner: Option<i64>,
    spun: Option<i64>,
    prompt_id: Option<Box<str>>,
    prompted: bool,
    delivered: bool,
    interrupted: bool,
    star_showing: bool,
    repaint_due: bool,
    compacting: bool,
    background: Background,
    open_tools: BTreeSet<String>,
    waits: Waits,
    awaiting_prompt: bool,
    pre_question: bool,
    lapsed_start: bool,
}

const ENDINGS: [Ending; 4] = [
    Ending::Running,
    Ending::Exited,
    Ending::Stopped,
    Ending::Failed,
];

fn freeze(adapter: &ClaudeCode, now: i64) -> Frozen {
    let ClaudeCode {
        status,
        ending,
        after_pre_tool_use,
        star_parked_since,
        spinner_at,
        prompt_id,
        prompted,
        delivered,
        spun_at,
        interrupted,
        star_showing,
        repaint_due,
        compacting,
        background,
        open_tools,
        waits,
        awaiting_prompt,
        pre_question,
        lapsed_start,
        hooked: _,
        clock: _,
        // Counters, labels and the ten-minute stall: none of them decides a Kind here.
        completed: _,
        turn_started: _,
        completed_turn: _,
        finished: _,
        final_text: _,
        compactions: _,
        last_compaction: _,
        active_at: _,
        unclear: _,
        commands: _,
        commands_asked: _,
        source: _,
    } = adapter;
    let age = |at: &Option<i64>, hold: i64| at.map(|at| (now - at).min(hold));
    Frozen {
        status: status
            .as_ref()
            .map(|s| (kind_index(s.kind), s.label.clone())),
        ending: ENDINGS.iter().position(|e| e == ending).unwrap() as u8,
        after_pre_tool_use: *after_pre_tool_use,
        star_parked: age(star_parked_since, STAR_HOLD),
        spinner: age(spinner_at, SPINNER_HOLD),
        spun: age(spun_at, SPINNER_HOLD),
        prompt_id: prompt_id.clone(),
        prompted: *prompted,
        delivered: *delivered,
        interrupted: *interrupted,
        star_showing: *star_showing,
        repaint_due: *repaint_due,
        compacting: *compacting,
        background: (**background).clone(),
        open_tools: open_tools.clone(),
        waits: waits.clone(),
        awaiting_prompt: *awaiting_prompt,
        pre_question: *pre_question,
        lapsed_start: *lapsed_start,
    }
}

fn kind_index(kind: Kind) -> usize {
    KINDS.iter().position(|k| *k == kind).unwrap()
}

struct Live {
    now: Arc<AtomicI64>,
    adapter: ClaudeCode,
}

impl Live {
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(START));
        let clock = now.clone();
        let adapter = ClaudeCode::starting(move || clock.load(Ordering::Relaxed));
        Self { now, adapter }
    }

    fn thaw(frozen: &Frozen) -> Self {
        let mut live = Self::new();
        let since = |age: Option<i64>| age.map(|age| START - age);
        let frozen = frozen.clone();
        let adapter = &mut live.adapter;
        adapter.status = frozen.status.map(|(kind, label)| Status {
            kind: KINDS[kind],
            label,
            since: START,
            finished: "0".into(),
            waiting: None,
        });
        adapter.ending = ENDINGS[usize::from(frozen.ending)];
        adapter.after_pre_tool_use = frozen.after_pre_tool_use;
        adapter.star_parked_since = since(frozen.star_parked);
        adapter.spinner_at = since(frozen.spinner);
        adapter.spun_at = since(frozen.spun);
        adapter.prompt_id = frozen.prompt_id;
        adapter.prompted = frozen.prompted;
        adapter.delivered = frozen.delivered;
        adapter.interrupted = frozen.interrupted;
        adapter.star_showing = frozen.star_showing;
        adapter.repaint_due = frozen.repaint_due;
        adapter.compacting = frozen.compacting;
        *adapter.background = frozen.background;
        adapter.open_tools = frozen.open_tools;
        adapter.waits = frozen.waits;
        adapter.awaiting_prompt = frozen.awaiting_prompt;
        adapter.pre_question = frozen.pre_question;
        adapter.lapsed_start = frozen.lapsed_start;
        live
    }

    fn freeze(&self) -> Frozen {
        freeze(&self.adapter, self.now.load(Ordering::Relaxed))
    }

    fn shown(&self) -> Option<Kind> {
        self.adapter.status.as_ref().map(|status| status.kind)
    }

    fn see(&mut self, sent: Sent) {
        let observation = match sent {
            Sent::Hook(payload) => Observation::Signal(payload),
            Sent::Title(title) => Observation::Title(title.into()),
            Sent::Report(kind) => Observation::Program {
                status: Status {
                    kind,
                    label: String::new(),
                    since: START,
                    finished: "0".into(),
                    waiting: None,
                },
                blocked: None,
            },
            Sent::Delivered => Observation::Delivered,
            Sent::Interrupted => Observation::Interrupted,
            Sent::Exit(code) => Observation::Exit { code },
            Sent::Stopped => Observation::Stopped,
            Sent::Processes { shells } => return self.read_processes(shells),
            Sent::Reopened => return self.reopen(),
        };
        self.adapter.observe(observation);
    }

    fn reopen(&mut self) {
        let kept = self.adapter.view();
        let now = self.now.load(Ordering::Relaxed);
        *self = Self::new();
        self.now.store(now, Ordering::Relaxed);
        if let Some(background) = kept.retained {
            self.adapter.observe(Observation::Resumed(background));
        }
        let lasting = |s: &Status| !matches!(s.kind, Kind::Error | Kind::Done);
        if let Some(status) = kept.status.filter(lasting) {
            self.adapter.observe(Observation::Restored(status));
        }
    }

    fn read_processes(&mut self, shells: bool) {
        if !self.adapter.view().needs_snapshot {
            return;
        }
        let table = if shells { vec![shell()] } else { Vec::new() };
        self.adapter.observe(Observation::Processes {
            root: ROOT,
            table: Ok(table),
        });
    }

    fn settle(&mut self, spins: bool, shells: bool) {
        let start = self.now.load(Ordering::Relaxed);
        for second in 1..=SETTLE_SECONDS {
            let until = start + second * 1000;
            while let Some(due) = self.adapter.tick_at().filter(|due| *due <= until) {
                self.now.fetch_max(due, Ordering::Relaxed);
                self.adapter.observe(Observation::Tick);
                if self.adapter.tick_at() == Some(due) {
                    break;
                }
            }
            self.now.store(until, Ordering::Relaxed);
            if second * 1000 % POLL_MS == 0 {
                self.read_processes(shells);
            }
            if spins {
                self.adapter.observe(Observation::Title(SPIN.into()));
            }
        }
    }
}

fn shell() -> Process {
    let line = "bash -c source /h/.claude/shell-snapshots/snapshot-bash-1.sh && eval 'make'";
    Process {
        pid: 10,
        parent: ROOT,
        started: 0,
        command: line.split_whitespace().map(str::to_owned).collect(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Fault {
    Lost,
    Late,
    Twice,
    AgainLate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Wrong {
    HiddenDialog,
    HiddenQuestion,
    Over,
    Run,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Node {
    frozen: Frozen,
    world: World,
    owing: Option<String>,
    fault: Option<String>,
    /// While the shown Status and the truth differ: the act they parted on.
    parted: Option<Act>,
    judged_wrong: bool,
}

pub struct Seen {
    pub states: usize,
    pub settled: usize,
    pub depth: usize,
    pub closed: bool,
    pub wrong: BTreeMap<Class, String>,
}

fn wrong(world: &World, shown: Option<Kind>) -> Option<Wrong> {
    let needs_you = shown == Some(Kind::NeedsYou);
    match (world.awaits_person(), needs_you) {
        (true, false) if world.dialog_open() => Some(Wrong::HiddenDialog),
        (true, false) => Some(Wrong::HiddenQuestion),
        (false, true) => Some(Wrong::Over),
        (false, false) => world.runs_unlike(shown).then_some(Wrong::Run),
        (true, true) => None,
    }
}

pub type Class = (Wrong, String);

/// Visits every order of acts up to `deepest`, or all of them when none is new sooner.
/// `known` classes are left out of the result.
pub fn explore(limits: Limits, deepest: usize, faults: bool, known: &BTreeSet<Class>) -> Seen {
    let mut live = Live::new();
    live.see(Sent::Hook(
        serde_json::json!({"hook_event_name": "SessionStart", "source": "startup"}),
    ));
    live.see(World::new(limits).sign());
    let first = Node {
        frozen: live.freeze(),
        world: World::new(limits),
        owing: None,
        fault: None,
        parted: None,
        judged_wrong: false,
    };
    let mut seen = HashSet::from([print_of(&first)]);
    let mut trail: Vec<(usize, String)> = vec![(0, String::new())];
    let mut layer = vec![(0, first)];
    let mut found = Seen {
        states: 0,
        settled: 0,
        depth: 0,
        closed: false,
        wrong: BTreeMap::new(),
    };
    while !layer.is_empty() && found.depth < deepest {
        let mut next = Vec::new();
        for (at, node) in layer {
            for act in node.world.acts(limits) {
                for (name, step) in steps(&node, act, limits, faults) {
                    if act == Act::Settles || !step.world.alive() {
                        found.settled += 1;
                        if step.judged_wrong && !node.judged_wrong {
                            let kind = KINDS[step.frozen.status.as_ref().unwrap().0];
                            let wrong = wrong(&step.world, Some(kind)).unwrap();
                            let class = (wrong, cause(wrong, &step));
                            let class = match &step.fault {
                                _ if known.contains(&class) => None,
                                Some(fault) => Some((wrong, fault.clone())),
                                None => Some(class),
                            };
                            if let Some(class) = class {
                                found.wrong.entry(class).or_insert_with(|| {
                                    format!("{} > {name} [{kind:?}]", path(&trail, at))
                                });
                            }
                        }
                    }
                    if seen.insert(print_of(&step)) {
                        trail.push((at, name));
                        next.push((trail.len() - 1, step));
                    }
                }
            }
        }
        found.depth += usize::from(!next.is_empty());
        layer = next;
    }
    found.states = seen.len();
    found.closed = layer.is_empty();
    found
}

fn print_of(node: &Node) -> (u64, u64) {
    let salted = |salt: u8| {
        let mut hasher = DefaultHasher::new();
        (salt, node).hash(&mut hasher);
        hasher.finish()
    };
    (salted(0), salted(1))
}

fn cause(wrong: Wrong, node: &Node) -> String {
    if let Some(act) = node.world.upset() {
        return format!("{act:?} with a dialog open");
    }
    match node.parted {
        Some(Act::Stops { .. }) if wrong == Wrong::HiddenDialog => "Stops".into(),
        Some(act) => format!("{act:?}")
            .replace("Helper(0)", "Helper")
            .replace("Helper(1)", "Helper"),
        None => String::new(),
    }
}

fn path(trail: &[(usize, String)], mut at: usize) -> String {
    let mut names = Vec::new();
    while at != 0 {
        names.push(trail[at].1.as_str());
        at = trail[at].0;
    }
    names.reverse();
    names.join(" > ")
}

fn steps(node: &Node, act: Act, limits: Limits, faults: bool) -> Vec<(String, Node)> {
    let mut plans = vec![None];
    if faults && node.fault.is_none() {
        let sent = node.world.clone().act(act, limits);
        for (at, sent) in sent.iter().enumerate() {
            if matches!(sent, Sent::Hook(_)) {
                let all = [Fault::Lost, Fault::Late, Fault::Twice, Fault::AgainLate];
                plans.extend(all.map(|fault| Some((at, fault))));
            }
        }
    }
    plans
        .into_iter()
        .map(|plan| step(node, act, limits, plan))
        .collect()
}

fn step(node: &Node, act: Act, limits: Limits, plan: Option<(usize, Fault)>) -> (String, Node) {
    let mut live = Live::thaw(&node.frozen);
    let mut next = node.clone();
    let late = next.owing.take();
    let before = wrong(&next.world, live.shown());
    let mut name = format!("{act:?}");
    for (at, sent) in next.world.act(act, limits).into_iter().enumerate() {
        let fault = plan.filter(|(hit, _)| *hit == at).map(|(_, fault)| fault);
        let (Some(fault), Sent::Hook(payload)) = (fault, &sent) else {
            live.see(sent);
            continue;
        };
        let event = payload["hook_event_name"].as_str().unwrap();
        name = format!("{name} ({fault:?} {event})");
        next.fault = Some(format!("{fault:?} {event}"));
        match fault {
            Fault::Lost => {}
            Fault::Late => next.owing = Some(payload.to_string()),
            Fault::Twice => {
                live.see(Sent::Hook(payload.clone()));
                live.see(sent);
            }
            Fault::AgainLate => {
                next.owing = Some(payload.to_string());
                live.see(sent);
            }
        }
    }
    if act == Act::Settles {
        live.settle(next.world.spins(), next.world.shells());
    }
    if let Some(late) = late {
        live.see(Sent::Hook(serde_json::from_str::<Value>(&late).unwrap()));
    }
    let after = wrong(&next.world, live.shown());
    next.parted = match after {
        None => None,
        Some(_) if after == before && next.parted.is_some() => next.parted,
        Some(_) => Some(act),
    };
    if act == Act::Settles || !next.world.alive() {
        next.judged_wrong = after.is_some();
    }
    next.frozen = live.freeze();
    (name, next)
}
