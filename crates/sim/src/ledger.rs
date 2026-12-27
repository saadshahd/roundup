//! Every order given, the answer its giver got, and every time it reached the one who works on it.

use serde_json::Value;
use std::time::Duration;

pub type OrderId = usize;

/// What roundup promises for each kind is quoted from this repository: a scenario by its heading, a document by its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first prompt of a new agent.
    ///
    /// The reply names the agent; the prompt is typed or comes with the start. "Message written once per Attempt"
    /// (scenarios/prompt-once.md, EO1a). When it does not arrive, the row of the agent says `undelivered`.
    First,
    /// Text that the user sends to an agent as its next prompt.
    ///
    /// The reply is empty when it was typed, or `waiting` with the number of a Message (scenarios/agent-turn-status.md,
    /// TS19). The same text to several agents is one order for each (scenarios/prompt-fanout-and-resume.md, FP11764a).
    Prompt,
    /// Text that the user writes in the App's bar for a Workstream.
    ///
    /// The reply is the Ask with its number; its part is `queued`, then "typed" "at most once" in the order given, or
    /// `failed` with a reason (scenarios/ask-bar.md, A40 and A41).
    Ask,
    /// A note between two agents, or from the user.
    ///
    /// The reply is the Message with its number. It is `pending` until the receiver's transcript shows it, then
    /// `delivered`, or `dropped` with a reason (docs/messages.md:13); a restart sends it at most once more under the same
    /// number (docs/messages.md:58). A Message that the user removed is `dropped`, and never comes (scenarios/messages.md, B3).
    Note,
    /// A note that comes with the receiver's next tool result, and never a second time at its rest
    /// (scenarios/door-control-honesty.md, AX11208a).
    Urgent,
    /// "No timer or hop passes it on […] and a question nobody answers stays as its status says" (docs/messages.md:70).
    Question,
    /// A note that names the question it answers.
    Answer,
    /// The last words of an agent whose parent waits for them. A child that comes to rest is told of to its parent
    /// (scenarios/messages.md, B19 to B23 and B43; scenarios/settle-*.md).
    Report,
    /// A request to be woken when other agents rest, or at a set time.
    ///
    /// The reply names the request. Exactly one note comes and then the request is gone, over any restart (B42, B44); it
    /// comes when the agents rest or at "its exact due instant", and one that fell due while roundup was away comes "once
    /// without waiting" (docs/messages.md:274). The same request made again renews the first (RPW1).
    Wake,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The giver still waits.
    Waiting,
    /// roundup said yes; the reply.
    Accepted(Value),
    /// roundup said no, so nothing may come of it.
    Refused(String),
    /// The connection ended or the time ran out before an answer: the giver cannot know.
    Unknown(String),
}

#[derive(Clone, Debug)]
pub struct Reach {
    pub at: Duration,
    /// The key of the agent whose model took a turn on it.
    pub agent: String,
    /// How it came: typed, as a note, in the context.
    pub via: &'static str,
    /// What was wrong with the moment at which it came.
    pub flaw: Option<String>,
}

/// For a wake: whom it waits for, and until when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wait {
    pub names: Vec<String>,
    pub any: bool,
    pub minutes: u64,
    /// By the clock on the wall, in milliseconds; known once roundup has said yes.
    pub due: Option<u64>,
}

impl Wait {
    pub fn words(&self) -> String {
        let who = self.names.join(if self.any { " or " } else { " and " });
        format!(
            "Wake me when {who} rests, or after {} minutes.",
            self.minutes
        )
    }
}

#[derive(Clone, Debug)]
pub struct Order {
    pub from: String,
    /// The name of the agent it is for.
    pub to: String,
    /// The Project in which it was given.
    pub project: usize,
    pub kind: Kind,
    pub text: String,
    /// One for each time the giver gave it: a careful giver looks before it gives the same order again.
    pub answers: Vec<Answer>,
    pub reached: Vec<Reach>,
    /// The giver ended its turn on these words, so roundup has to tell its parent that it is finished.
    pub ended: bool,
    /// When roundup confirmed that it is taken back, or that a newer one stands for it.
    pub taken_back: Option<Duration>,
    /// Someone asked to take it back, and no answer came.
    pub maybe_taken_back: bool,
    /// For a first order: its agent takes the place of the one that gave it.
    pub takes_place: bool,
    /// When roundup said yes, by the clock on the wall.
    pub since: Option<u64>,
    pub wait: Option<Wait>,
}

impl Order {
    /// roundup said yes, or it owes this without being asked: words at the end of a turn that no call carried.
    pub fn accepted(&self) -> bool {
        let uncalled = self.answers == [Answer::Waiting];
        self.ended && uncalled || self.reply().is_some()
    }

    pub fn reply(&self) -> Option<&Value> {
        self.answers.iter().find_map(|answer| match answer {
            Answer::Accepted(reply) => Some(reply),
            _ => None,
        })
    }

    /// The number of the Message that carries it, when roundup named one.
    pub fn message(&self) -> Option<u64> {
        let reply = self.reply()?;
        match self.kind {
            Kind::Note | Kind::Urgent | Kind::Question | Kind::Answer => reply["id"].as_u64(),
            Kind::Prompt => reply["message"].as_u64(),
            Kind::First | Kind::Ask | Kind::Report | Kind::Wake => None,
        }
    }

    /// The Ask that carries it.
    pub fn ask(&self) -> Option<&str> {
        let reply = self.reply().filter(|_| self.kind == Kind::Ask)?;
        reply["id"].as_str()
    }

    fn refused(&self) -> bool {
        self.answers
            .iter()
            .all(|answer| matches!(answer, Answer::Refused(_)))
    }
}

#[derive(Default)]
pub struct Ledger {
    pub orders: Vec<Order>,
}

impl Ledger {
    pub fn give(&mut self, from: &str, to: &str, kind: Kind, text: &str) -> OrderId {
        self.orders.push(Order {
            from: from.to_owned(),
            to: to.to_owned(),
            project: 0,
            kind,
            text: text.to_owned(),
            answers: vec![Answer::Waiting],
            reached: Vec::new(),
            ended: false,
            taken_back: None,
            maybe_taken_back: false,
            takes_place: false,
            since: None,
            wait: None,
        });
        self.orders.len() - 1
    }

    /// The order that made the agent with this name.
    pub fn first(&self, name: &str) -> Option<&Order> {
        let mut orders = self.orders.iter();
        orders.find(|order| order.kind == Kind::First && order.to == name)
    }

    /// The same order once more, after its giver saw that the first did not arrive.
    pub fn give_again(&mut self, id: OrderId) {
        self.orders[id].answers.push(Answer::Waiting);
    }

    /// Notes what roundup said, at a time of the world and of the clock on the wall.
    pub fn answer(&mut self, id: OrderId, answer: Answer, at: Duration, wall: u64) {
        if let Answer::Accepted(reply) = &answer {
            self.orders[id].since.get_or_insert(wall);
            if let Some(wait) = &mut self.orders[id].wait {
                let minutes = if reply["fired"] == true {
                    0
                } else {
                    wait.minutes
                };
                wait.due = Some(wall + minutes * 60_000);
                let waiter = self.orders[id].from.clone();
                let renewed = self.orders[..id].iter_mut().filter(|other| {
                    other.kind == Kind::Wake
                        && other.from == waiter
                        && other
                            .reply()
                            .is_some_and(|known| known["id"] == reply["id"])
                });
                renewed.for_each(|other| other.taken_back = other.taken_back.or(Some(at)));
            }
        }
        *self.orders[id]
            .answers
            .last_mut()
            .expect("an order is given at least once") = answer;
    }

    pub fn end_turn_on(&mut self, id: OrderId) {
        self.orders[id].ended = true;
    }

    /// Notes what a model with this key and name took a turn on; returns the orders in it.
    pub fn reach(
        &mut self,
        at: Duration,
        (agent, name): (&str, &str),
        via: &'static str,
        text: &str,
    ) -> Vec<OrderId> {
        let spoken = self.orders.iter().filter(|order| order.wait.is_none());
        let mut texts: Vec<String> = spoken.map(|order| order.text.clone()).collect();
        texts.sort_unstable();
        texts.dedup();
        let mut found = Vec::new();
        for words in texts {
            for _ in text.matches(&words) {
                found.extend(self.meant(name, |order| order.wait.is_none() && order.text == words));
            }
        }
        found.extend(self.woken(name, text));
        found.sort_unstable();
        for id in &found {
            self.orders[*id].reached.push(Reach {
                at,
                agent: agent.to_owned(),
                via,
                flaw: None,
            });
        }
        found
    }

    /// Notes what an agent with this key and name read of the last words of others; returns the reports in it.
    pub fn hear(
        &mut self,
        at: Duration,
        (agent, name): (&str, &str),
        via: &'static str,
        text: &str,
    ) -> Vec<OrderId> {
        let mut found = Vec::new();
        for (id, order) in self.orders.iter_mut().enumerate() {
            if order.kind == Kind::Report && order.to == name && text.contains(&order.text) {
                order.reached.push(Reach {
                    at,
                    agent: agent.to_owned(),
                    via,
                    flaw: None,
                });
                found.push(id);
            }
        }
        found
    }

    /// Takes out what this agent has read since then; returns these orders.
    pub fn forget(&mut self, agent: &str, since: Duration) -> Vec<OrderId> {
        let orders = self.orders.iter_mut().enumerate();
        let forgotten = orders.filter_map(|(id, order)| {
            let known = order.reached.len();
            let new = |reach: &Reach| reach.agent == agent && reach.at >= since;
            order.reached.retain(|reach| !new(reach));
            (order.reached.len() < known).then_some(id)
        });
        forgotten.collect()
    }

    /// Of all orders that could be meant: one for this agent before one for another, and one that still has to come
    /// before one that came.
    fn meant(&self, name: &str, could: impl Fn(&Order) -> bool) -> Option<OrderId> {
        let owed = |order: &Order| {
            order.reached.is_empty() && !order.refused() && order.taken_back.is_none()
        };
        (0..self.orders.len())
            .filter(|id| could(&self.orders[*id]))
            .min_by_key(|id| (self.orders[*id].to != name, !owed(&self.orders[*id])))
    }

    /// The requests that the `[wake]` notes in a text answer: a note names each agent that was waited for.
    fn woken(&self, name: &str, text: &str) -> Vec<OrderId> {
        let notes = text.split("[wake]").skip(1);
        let answered = notes.filter_map(|note| {
            let lines = note.lines().take_while(|line| !line.starts_with('['));
            let mut named: Vec<&str> = lines
                .filter(|line| !line.starts_with(' '))
                .filter_map(|line| line.split_once(" is ").map(|(name, _)| name))
                .collect();
            named.sort_unstable();
            self.meant(name, |order| {
                order.wait.as_ref().is_some_and(|wait| {
                    let mut names: Vec<&str> = wait.names.iter().map(String::as_str).collect();
                    names.sort_unstable();
                    order.to == name && names == named
                })
            })
        });
        answered.collect()
    }
}
