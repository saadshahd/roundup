//! What the players of one world share.

use crate::app::App;
use crate::core::Core;
use crate::deck::Deck;
use crate::engine::{Engine, Team};
use crate::ledger::{Answer, Kind, Ledger, Order, OrderId, Wait};
use crate::link::joins;
use crate::stage::Stage;
use crate::trace;
use crate::trace::{Note, Trace};
use crate::user::YOU;
use futures::StreamExt;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

/// What a model does in the turn that an order starts.
#[derive(Clone, Debug)]
pub enum Act {
    /// Works with its own tools for some time between these seconds.
    Work(u64, u64),
    /// Starts an agent under itself.
    Spawn {
        name: String,
        text: String,
        then: Vec<Act>,
    },
    /// Writes to another agent, by its name, or to the user.
    Tell {
        to: String,
        kind: Kind,
        text: String,
        then: Vec<Act>,
    },
    /// Answers the question that it read last.
    Answer { to: String, text: String },
    /// Hands its work to a new agent that takes its place, which ends this one.
    HandOver {
        name: String,
        text: String,
        then: Vec<Act>,
    },
    /// Writes the note with this name from which another agent can go on.
    WriteNote(String),
    /// Asks to be woken when these agents rest, or after so many minutes.
    Wake { wait: Wait, then: Vec<Act> },
    /// Ends the turn with these words, which its parent waits for.
    Report(String),
    /// Looks up what the agents that it started have reported.
    ReadReports,
    /// Looks up the notes of which it got only the beginning.
    ReadWhole,
}

/// How often, in percent, a program does what real ones do now and then.
#[derive(Clone, Copy, Debug, Default)]
pub struct Habits {
    pub slow_start: u64,
    /// A hook that the machine is too busy for, so Claude Code gives up on it after its time limit.
    pub late_hook: u64,
    pub dies_in_turn: u64,
    /// The turn ends on an error of the model's service.
    pub failed_turn: u64,
    pub compacts: u64,
    pub refuses_resume: u64,
    /// Whether a note from another session also runs the hook for prompts: the public docs and ADR 0032 disagree.
    pub notes_run_prompt_hook: bool,
}

/// One Project with the App's window on it. Those of one world share all but these two.
#[derive(Clone)]
pub struct Town {
    pub app: Rc<App>,
    pub project: usize,
    pub stage: Rc<Stage>,
    pub core: Rc<Core>,
    pub ledger: Rc<RefCell<Ledger>>,
    pub trace: Rc<RefCell<Trace>>,
    pub plans: Rc<RefCell<BTreeMap<OrderId, Vec<Act>>>>,
    /// The name of each agent, by its key.
    pub names: Rc<RefCell<BTreeMap<String, String>>>,
    /// When each agent, by its key, was last seen to work or to be ready for work, by the clock on the wall.
    pub active: Rc<RefCell<BTreeMap<String, u64>>>,
    /// When the Mac last woke up, by the clock on the wall.
    pub woke: Rc<Cell<u64>>,
    pub deck: Rc<Deck>,
    pub habits: Habits,
    pub team: Rc<Team>,
}

/// How long an order may take, in milliseconds, once roundup, the Mac and its receiver are ready for it.
const LATE: u64 = 5 * 60_000;

/// Lets every stand-in that joins the world be played.
pub fn open(towns: &[Rc<Town>]) {
    let towns = towns.to_vec();
    let stage = Rc::clone(&towns[0].stage);
    let mut joined = joins(&stage);
    let player = Rc::clone(&stage);
    stage.play(async move {
        while let Some((link, mut said)) = joined.next().await {
            let Some(hello) = said.next().await else {
                continue;
            };
            match hello.body["role"].as_str() {
                Some("core") => player.play(Rc::clone(&towns[0].core).serve(link, hello)),
                program => {
                    let program = program.unwrap_or_default().to_owned();
                    let home = |town: &&Rc<Town>| town.app.is_home_of(&hello.body);
                    let town = towns
                        .iter()
                        .find(home)
                        .expect("a program works in a Project");
                    Engine::play(town, link, said, hello.body, &program);
                }
            }
        }
    });
}

impl Town {
    /// The only Project of a world, or the first of several.
    pub fn new(
        stage: &Rc<Stage>,
        trace: Rc<RefCell<Trace>>,
        app: Rc<App>,
        habits: Habits,
        team: Rc<Team>,
    ) -> Self {
        Self {
            app,
            project: 0,
            stage: Rc::clone(stage),
            core: Core::new(stage),
            ledger: Rc::default(),
            trace,
            plans: Rc::default(),
            names: Rc::default(),
            active: Rc::default(),
            woke: Rc::default(),
            deck: Rc::new(Deck::new(stage)),
            habits,
            team,
        }
    }

    pub fn wall(&self) -> u64 {
        self.stage.world.borrow().clock().now_wall_ms()
    }

    /// Two Projects number their agents alike, so everything outside of roundup knows an agent by this key.
    pub fn key(&self, id: &str) -> String {
        format!("{}/{id}", self.project)
    }

    pub fn christen(&self, id: &str, name: &str) {
        self.names
            .borrow_mut()
            .insert(self.key(id), name.to_owned());
    }

    /// What roundup calls the agent with this name, when that is known.
    pub fn id(&self, name: &str) -> String {
        let names = self.names.borrow();
        let here = self.key("");
        let mut known = names.iter().filter(|(_, known)| *known == name);
        let id = known.find_map(|(key, _)| key.strip_prefix(&here));
        id.unwrap_or(name).to_owned()
    }

    /// The agent works, or is ready to.
    pub fn is_active(&self, id: &str) {
        self.active.borrow_mut().insert(self.key(id), self.wall());
    }

    pub fn tell(&self, note: Note) {
        self.trace.borrow_mut().add(self.stage.now(), note);
    }

    pub fn name(&self, id: &str) -> String {
        self.names
            .borrow()
            .get(&self.key(id))
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    /// Takes the names of the agents from what roundup shows. One that took over the work of another has no name there.
    pub fn learn(&self, tree: &Value) {
        match tree {
            Value::Object(fields) => {
                if let (Some(id), Some(name)) = (tree["id"].as_str(), tree["name"].as_str())
                    && name != "New Agent"
                {
                    self.christen(id, name);
                }
                fields.values().for_each(|value| self.learn(value));
            }
            Value::Array(items) => items.iter().for_each(|value| self.learn(value)),
            _ => {}
        }
    }

    /// Who started an agent, when that was another agent.
    pub fn parent(&self, agent: &str) -> Option<String> {
        let ledger = self.ledger.borrow();
        let mut order = ledger.first(&self.name(agent))?;
        while order.takes_place {
            order = ledger.first(&order.from)?;
        }
        (order.from != YOU).then(|| order.from.clone())
    }

    /// The names of the agents that an agent asked for.
    pub fn children(&self, name: &str) -> Vec<String> {
        let ledger = self.ledger.borrow();
        let firsts = ledger
            .orders
            .iter()
            .filter(|order| order.kind == Kind::First && order.to != name);
        let names = firsts.map(|order| order.to.clone());
        names
            .filter(|child| self.parent(child).as_deref() == Some(name))
            .collect()
    }

    pub fn give(&self, from: &str, to: &str, kind: Kind, text: &str, then: Vec<Act>) -> OrderId {
        let id = {
            let mut ledger = self.ledger.borrow_mut();
            let id = ledger.give(from, to, kind, text);
            ledger.orders[id].project = self.project;
            id
        };
        self.plans.borrow_mut().insert(id, then);
        self.tell(
            Note::new(from, trace::given(kind, to, text))
                .to(to)
                .order(id),
        );
        id
    }

    pub fn answer(&self, id: OrderId, answer: Answer) {
        let (now, wall) = (self.stage.now(), self.wall());
        self.ledger.borrow_mut().answer(id, answer, now, wall);
    }

    /// The user stopped the wait of this agent; whether roundup confirmed it.
    pub fn take_back_wakes(&self, name: &str, confirmed: bool) {
        let now = self.stage.now();
        let mut ledger = self.ledger.borrow_mut();
        let open = ledger.orders.iter_mut().filter(|order| {
            order.kind == Kind::Wake && order.to == name && order.reached.is_empty()
        });
        for order in open {
            order.maybe_taken_back |= !confirmed;
            if confirmed {
                order.taken_back = order.taken_back.or(Some(now));
            }
        }
    }

    /// What is wrong with an order coming at this moment.
    fn flaw(&self, order: &Order, agent: &str, text: &str) -> Option<String> {
        let wall = self.wall();
        let active = self.active.borrow();
        let ready = [
            order.since?,
            self.woke.get(),
            self.app.up(),
            *active.get(agent)?,
        ];
        let mut ready = ready.into_iter().max()?;
        if let Some(wait) = &order.wait {
            let due = wait.due?;
            if text.contains("[wake] deadline") {
                if wall + 1000 < due {
                    let early = (due - wall) / 1000;
                    return Some(format!("it came {early} s before its time"));
                }
                ready = ready.max(due);
            } else {
                let names = self.names.borrow();
                let rested = wait.names.iter().filter_map(|name| {
                    let (key, _) = names.iter().find(|(_, known)| *known == name)?;
                    active.get(key).copied()
                });
                let rested = if wait.any { rested.min() } else { rested.max() };
                ready = ready.max(rested?);
            }
        } else if order.kind == Kind::Report {
            // It may wait for the reports of others, and then come in one note with theirs.
            return None;
        }
        let waited = wall.saturating_sub(ready);
        (waited > LATE).then(|| format!("it came {} minutes after it could", waited / 60_000))
    }

    /// Claude Code died before its transcript had what the model read since then; a resumed one knows nothing of it.
    pub fn forget(&self, id: &str, since: Duration) {
        let name = self.name(id);
        for id in self.ledger.borrow_mut().forget(&self.key(id), since) {
            self.tell(Note::new(&name, "dies before this is in its transcript").order(id));
        }
    }

    /// A model reads what others said last.
    pub fn hear(&self, id: &str, via: &'static str, text: &str) {
        let name = self.name(id);
        let reader = (&*self.key(id), &*name);
        let found = self
            .ledger
            .borrow_mut()
            .hear(self.stage.now(), reader, via, text);
        for id in found {
            if self.ledger.borrow().orders[id].reached.len() == 1 {
                self.tell(Note::new(&name, "reads the report").order(id));
            }
        }
    }

    /// A model takes a turn on `text`; returns what it does about it.
    pub fn reach(&self, id: &str, via: &'static str, text: &str) -> Vec<Act> {
        let agent = self.key(id);
        let found = {
            let reader = (&*agent, &*self.name(id));
            let mut ledger = self.ledger.borrow_mut();
            let found = ledger.reach(self.stage.now(), reader, via, text);
            for order in &found {
                let flaw = self.flaw(&ledger.orders[*order], &agent, text);
                let reach = ledger.orders[*order].reached.last_mut();
                reach.expect("it was just noted").flaw = flaw;
            }
            found
        };
        if let Some(first) = found.first() {
            let order = &self.ledger.borrow().orders[*first];
            if order.kind == Kind::First {
                let mut names = self.names.borrow_mut();
                names.entry(agent).or_insert_with(|| order.to.clone());
            }
        }
        let name = self.name(id);
        let mut acts = Vec::new();
        for id in found {
            let (kind, times) = {
                let order = &self.ledger.borrow().orders[id];
                (order.kind, order.reached.len())
            };
            let words = match (kind, times) {
                (Kind::Report, 1) => "reads the report",
                (Kind::Report, _) => continue,
                (Kind::Wake, 1) => "is woken",
                (Kind::Wake, _) => "is woken again",
                (_, 1) => "starts on it",
                (_, _) => "gets it again and starts on it again",
            };
            self.tell(Note {
                bad: times > 1,
                ..Note::new(&name, words).order(id)
            });
            if times == 1 {
                acts.extend(self.plans.borrow().get(&id).cloned().unwrap_or_default());
            }
        }
        acts
    }
}
