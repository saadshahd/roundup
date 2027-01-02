use serde_json::Value;
use std::time::Duration;

pub type OrderId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    First,
    Prompt,
    Ask,
    Note,
    Urgent,
    Question,
    Answer,
    Report,
    Wake,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Waiting,
    Accepted(Value),
    Refused(String),
    Unknown(String),
}

#[derive(Clone, Debug)]
pub struct Reach {
    pub at: Duration,
    pub agent: String,
    pub via: &'static str,
    pub flaw: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wait {
    pub names: Vec<String>,
    pub any: bool,
    pub minutes: u64,
    pub asked: u64,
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
    pub to: String,
    pub project: usize,
    pub kind: Kind,
    pub text: String,
    pub answers: Vec<Answer>,
    pub reached: Vec<Reach>,
    pub ended: bool,
    pub taken_back: Option<Duration>,
    pub maybe_taken_back: bool,
    pub takes_place: bool,
    pub since: Option<u64>,
    pub taken: Option<Duration>,
    pub wait: Option<Wait>,
}

impl Order {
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

    pub fn message(&self) -> Option<u64> {
        let reply = self.reply()?;
        match self.kind {
            Kind::Note | Kind::Urgent | Kind::Question | Kind::Answer => reply["id"].as_u64(),
            Kind::Prompt => reply["message"].as_u64(),
            Kind::First | Kind::Ask | Kind::Report | Kind::Wake => None,
        }
    }

    pub fn ask(&self) -> Option<&str> {
        let reply = self.reply().filter(|_| self.kind == Kind::Ask)?;
        reply["id"].as_str()
    }

    pub fn is_named_in(&self, note: &str) -> bool {
        let lines = note.lines().take_while(|line| !line.starts_with('['));
        let mut named: Vec<&str> = lines
            .filter(|line| !line.starts_with(' '))
            .filter_map(|line| line.split_once(" is ").map(|(name, _)| name))
            .collect();
        named.sort_unstable();
        self.wait.as_ref().is_some_and(|wait| {
            let mut names: Vec<&str> = wait.names.iter().map(String::as_str).collect();
            names.sort_unstable();
            names == named
        })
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
            taken: None,
            wait: None,
        });
        self.orders.len() - 1
    }

    pub fn first(&self, name: &str) -> Option<&Order> {
        let mut orders = self.orders.iter();
        orders.find(|order| order.kind == Kind::First && order.to == name)
    }

    fn join(&mut self, id: OrderId, at: Duration) {
        let (earlier, rest) = self.orders.split_at_mut(id);
        let order = &rest[0];
        if order.message().is_none() {
            return;
        }
        let same = earlier.iter_mut().filter(|known| {
            known.message() == order.message()
                && (&known.to, &known.text) == (&order.to, &order.text)
                && known.reached.is_empty()
        });
        same.for_each(|known| known.taken_back = known.taken_back.or(Some(at)));
    }

    pub fn give_again(&mut self, id: OrderId) {
        self.orders[id].answers.push(Answer::Waiting);
    }

    pub fn answer(&mut self, id: OrderId, answer: Answer, at: Duration, wall: u64) {
        if let Answer::Accepted(reply) = &answer {
            self.orders[id].since.get_or_insert(wall);
            self.orders[id].taken.get_or_insert(at);
            if let Some(wait) = &mut self.orders[id].wait {
                let minutes = if reply["fired"] == true {
                    0
                } else {
                    wait.minutes
                };
                wait.due = Some(wait.asked + minutes * 60_000);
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
        self.join(id, at);
    }

    pub fn end_turn_on(&mut self, id: OrderId) {
        self.orders[id].ended = true;
    }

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
                found.extend(self.meant(name, &found, |order| {
                    order.wait.is_none() && order.text == words
                }));
            }
        }
        self.woken(name, text, &mut found);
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

    fn meant(
        &self,
        name: &str,
        found: &[OrderId],
        could: impl Fn(&Order) -> bool,
    ) -> Option<OrderId> {
        let owed = |id: &OrderId| {
            let order = &self.orders[*id];
            let came = !order.reached.is_empty() || found.contains(id);
            !came && !order.refused() && order.taken_back.is_none()
        };
        (0..self.orders.len())
            .filter(|id| could(&self.orders[*id]))
            .min_by_key(|id| {
                let order = &self.orders[*id];
                (
                    order.to != name,
                    !owed(id),
                    !order.accepted() && order.answers.last() != Some(&Answer::Waiting),
                )
            })
    }

    fn woken(&self, name: &str, text: &str, found: &mut Vec<OrderId>) {
        for note in text.split("[wake]").skip(1) {
            found.extend(self.meant(name, found, |order| {
                order.to == name && order.is_named_in(note)
            }));
        }
    }
}
