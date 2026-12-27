//! The person at the App: gives orders, and when an answer does not come, looks before giving the order again.

use crate::app::Failure;
use crate::ledger::{Answer, Kind, OrderId};
use crate::model::contains;
use crate::town::{Act, Town};
use crate::trace::{Note, plain};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

pub const YOU: &str = "You";
const AWAY: &str = "roundup is not running";

/// The first number of seconds after which the user looks whether an unanswered order is there.
const LOOK: std::ops::Range<u64> = 5_000..20_000;

#[derive(Clone)]
pub struct User(pub Rc<Town>);

impl User {
    /// Makes a Workstream and starts its lead agent on a first prompt.
    pub async fn open_workstream(&self, name: &str, text: &str, then: Vec<Act>) -> Option<String> {
        let town = &self.0;
        let mut id = None;
        while id.is_none() {
            town.app.served().await.then_some(())?;
            // Asked again only when the tree does not show it, as a person would.
            id = self.find(name).await;
            if id.is_none() {
                let made = town
                    .app
                    .call(
                        "rail.createWorkstream",
                        json!({"name": name, "parent": null}),
                    )
                    .await;
                id = made
                    .ok()
                    .and_then(|made| made["id"].as_str().map(str::to_owned));
            }
            if id.is_none() {
                town.stage.pause(LOOK).await;
            }
        }
        let id = id?;
        town.christen(&id, name);
        let order = town.give(YOU, name, Kind::First, text, then);
        let mut start = json!({"id": id, "prompt": text});
        town.team.ask(name, &mut start);
        self.order(order, "rail.startDoor", start).await;
        Some(id)
    }

    /// The id that the App's tree shows for a name.
    pub async fn find(&self, name: &str) -> Option<String> {
        let tree = self.0.app.ask("rail.tree", json!({})).await.ok()?;
        node(&tree, name).and_then(|node| node["id"].as_str().map(str::to_owned))
    }

    /// Resumes an agent that the tree shows as ended with a conversation to go on with, and says whether there was one.
    pub async fn resume(&self, name: &str) -> bool {
        let town = &self.0;
        for tried in 0..3 {
            let tree = town
                .app
                .ask("rail.tree", json!({}))
                .await
                .unwrap_or_default();
            let Some(node) = node(&tree, name) else {
                return tried > 0;
            };
            if !ended(node) || node["can_resume"] != true {
                return tried > 0;
            }
            town.tell(
                Note::new(YOU, format!("see that {name} has stopped, and resume it")).to(name),
            );
            if let Err(Failure::Refused(why)) = town
                .app
                .call("agent.resume", json!({"id": node["id"]}))
                .await
            {
                town.tell(Note::new("roundup", format!("does not resume {name}: {why}")).to(YOU));
            }
            town.stage.pause(LOOK).await;
        }
        true
    }

    /// Sees to it that none of these agents is left stopped. What waits for a resumed agent stays there until the user has
    /// said something to it.
    pub async fn see_to(&self, names: &[&str]) -> bool {
        let mut any = false;
        for name in names {
            if self.resume(name).await {
                let text = format!("{name}, please go on where you stopped.");
                self.prompt(name, &text, vec![Act::Work(1, 5)]).await;
                any = true;
            }
        }
        any
    }

    /// Sends text as the agent's next prompt.
    pub async fn prompt(&self, name: &str, text: &str, then: Vec<Act>) -> Option<OrderId> {
        self.resume(name).await;
        let id = self.find(name).await?;
        let order = self.0.give(YOU, name, Kind::Prompt, text, then);
        self.order(order, "agent.prompt", json!({"id": id, "text": text}))
            .await;
        Some(order)
    }

    /// Sends a Message: a note, one that is urgent, or a question.
    pub async fn send(
        &self,
        kind: Kind,
        name: &str,
        text: &str,
        then: Vec<Act>,
    ) -> Option<OrderId> {
        let id = self.find(name).await?;
        let order = self.0.give(YOU, name, kind, text, then);
        let word = if kind == Kind::Question {
            "question"
        } else {
            "note"
        };
        let message = json!({
            "to": id, "kind": word, "body": text, "replyTo": null, "urgent": kind == Kind::Urgent,
        });
        self.order(order, "message.send", message).await;
        Some(order)
    }

    /// Answers the question that an agent asked the user, once it is there.
    pub async fn reply(&self, name: &str, text: &str, then: Vec<Act>) {
        let Some(id) = self.find(name).await else {
            return;
        };
        for _ in 0..20 {
            let list = self.list().await;
            let mut open = list.as_array().into_iter().flatten();
            let question = open.find(|message| {
                message["kind"] == "question"
                    && message["to"] == "you"
                    && message["from"]["id"] == id.as_str()
            });
            if let Some(question) = question {
                let order = self.0.give(YOU, name, Kind::Answer, text, then);
                let message =
                    json!({"to": id, "kind": "note", "body": text, "replyTo": question["id"]});
                self.order(order, "message.send", message).await;
                return;
            }
            self.0.stage.pause(LOOK).await;
        }
    }

    /// Takes back an order that waits; whether roundup says that it is taken back.
    pub async fn take_back(&self, order: OrderId) -> bool {
        let town = &self.0;
        let Some(message) = town.ledger.borrow().orders[order].message() else {
            return false;
        };
        town.tell(Note::new(YOU, "take it back").order(order));
        let answer = town.app.ask("message.drop", json!({"id": message})).await;
        let done = answer.is_ok_and(|message| message["status"] == "dropped");
        if done {
            town.ledger.borrow_mut().orders[order].taken_back = Some(town.stage.now());
        }
        let says = if done {
            "says that it is taken back"
        } else {
            "says that it is too late to take it back"
        };
        town.tell(Note::new("roundup", says).to(YOU).order(order));
        done
    }

    /// Takes back all that waits for an agent.
    pub async fn take_all_back(&self, name: &str) {
        let Some(id) = self.find(name).await else {
            return;
        };
        let town = &self.0;
        town.tell(Note::new(YOU, "take back all that waits for it").to(name));
        let answer = town.app.call("message.dropUnsent", json!({"id": id})).await;
        let now = town.stage.now();
        for order in &mut town.ledger.borrow_mut().orders {
            let Some(message) = order.message().filter(|_| order.to == name) else {
                continue;
            };
            match &answer {
                Ok(gone) if contains(gone, "id", &message.into()) => order.taken_back = Some(now),
                Err(Failure::Cut(_)) => order.maybe_taken_back = true,
                _ => {}
            }
        }
    }

    /// The first wait that the row of an agent shows.
    pub async fn shown_wait(&self, name: &str) -> Option<Value> {
        let tree = self.0.app.ask("rail.tree", json!({})).await.ok()?;
        node(&tree, name)?["waits"].get(0).cloned()
    }

    /// Presses a button of an agent's row; what roundup answers.
    pub async fn press(&self, method: &str, name: &str, words: &str) -> Option<Value> {
        let id = self.find(name).await?;
        self.0.tell(Note::new(YOU, words).to(name));
        self.0.app.call(method, json!({"id": id})).await.ok()
    }

    /// Asks roundup for something that is no order by itself; what roundup answers.
    pub async fn call(&self, method: &str, params: Value, words: &str) -> Option<Value> {
        self.0.tell(Note::new(YOU, words));
        self.0.app.call(method, params).await.ok()
    }

    /// Starts an agent by hand, by itself or in a Workstream.
    pub async fn start_agent(&self, name: &str, parent: Option<&str>, text: &str, then: Vec<Act>) {
        let order = self.0.give(YOU, name, Kind::First, text, then);
        let project = &self.0.app.project;
        let mut call = json!({"cwd": project, "name": name, "parent": parent, "prompt": text});
        self.0.team.ask(name, &mut call);
        self.order(order, "agent.spawn", call).await;
        self.find(name).await;
    }

    /// Writes to the lead of a Workstream in the App's bar.
    pub async fn ask(&self, name: &str, text: &str, then: Vec<Act>) {
        self.resume(name).await;
        let order = self.0.give(YOU, name, Kind::Ask, text, then);
        let call = json!({"text": format!("@{name} {text}")});
        self.order(order, "ask.send", call).await;
    }

    /// Writes a Todo and gives it a Workstream of its own, which starts now or later; the number of the Todo.
    pub async fn start_todo(
        &self,
        name: &str,
        text: &str,
        start: Value,
        then: Vec<Act>,
    ) -> Option<u64> {
        let town = &self.0;
        let mut todo = None;
        while todo.is_none() {
            town.app.served().await.then_some(())?;
            let made = town
                .app
                .call(
                    "todo.create",
                    json!({"title": format!("Todo for {name}"), "body": text}),
                )
                .await;
            todo = made.ok().and_then(|made| made["id"].as_u64());
            if todo.is_none() {
                town.stage.pause(LOOK).await;
            }
        }
        let order = town.give(YOU, name, Kind::First, text, then);
        let call = json!({"id": todo, "name": name, "start": start});
        self.order(order, "todo.startWorkstream", call).await;
        self.find(name).await;
        todo
    }

    /// Starts an agent that keeps its first order; whether roundup took it.
    pub async fn open_mode(&self, name: &str, text: &str, then: Vec<Act>) -> bool {
        let mut id = self.find(name).await;
        while id.is_none() {
            if !self.0.app.served().await {
                return false;
            }
            let call = json!({"name": name, "prompt": text});
            drop(self.0.app.call("agent.createMode", call).await);
            self.0.stage.pause(500..2_000).await;
            id = self.find(name).await;
        }
        let order = self.0.give(YOU, name, Kind::First, text, then);
        let mut call = json!({"id": id, "request": text});
        self.0.team.ask(name, &mut call);
        self.order(order, "agent.restartMode", call).await;
        true
    }

    /// Changes the first order that an agent keeps, and starts it again, which begins with the new one.
    pub async fn change_mode(&self, name: &str, text: &str, then: Vec<Act>) {
        let Some(id) = self.find(name).await else {
            return;
        };
        let words = format!("change its first order to \"{text}\"");
        let changed = json!({"id": id, "prompt": text});
        if self
            .call("agent.setModePrompt", changed, &words)
            .await
            .is_none()
        {
            return;
        }
        let order = self.0.give(YOU, name, Kind::First, text, then);
        let mut call = json!({"id": id, "request": text});
        self.0.team.ask(name, &mut call);
        self.order(order, "agent.restartMode", call).await;
    }

    /// Calls it a day, and sees for some minutes which notes the agents write before they end; the names of these.
    pub async fn call_it_a_day(&self, scope: &str) -> BTreeSet<String> {
        let town = &self.0;
        let mut notes = BTreeSet::new();
        let call = json!({"scope": scope});
        self.call("agent.callItADay", call, "call it a day").await;
        for _ in 0..180 {
            town.stage.sleep(Duration::from_secs(1)).await;
            let pads = town.app.ask("pad.list", json!({})).await;
            let pads = pads.unwrap_or_default();
            let names = pads.as_array().into_iter().flatten();
            notes.extend(names.filter_map(|pad| pad["name"].as_str().map(str::to_owned)));
        }
        notes
    }

    /// Lets new agents go on with the work of those of these that have ended and left a note; each begins with the first
    /// order of the old one.
    pub async fn pick_up(
        &self,
        scope: &str,
        names: &[&str],
        notes: &BTreeSet<String>,
        then: Vec<Act>,
    ) {
        let town = &self.0;
        let tree = town.app.ask("rail.tree", json!({})).await;
        let tree = tree.unwrap_or_default();
        let mut firsts = Vec::new();
        for name in names {
            let Some(old) = node(&tree, name).filter(|old| ended(old)) else {
                continue;
            };
            let pad = format!("note-{}", old["id"].as_str().unwrap_or_default());
            if !notes.contains(&pad) {
                continue;
            }
            let text = town
                .ledger
                .borrow()
                .first(name)
                .map(|order| order.text.clone());
            let new = format!("Continues {name}");
            let text = text.expect("an agent has a first order");
            let order = town.give(YOU, &new, Kind::First, &text, then.clone());
            firsts.push((order, new, old["id"].clone()));
        }
        let call = json!({"scope": scope});
        let picked = town.app.call("agent.pickUp", call).await;
        for (order, new, old) in firsts {
            let answer = match &picked {
                Ok(reply) if contains(&reply["failed"], "id", &old) => {
                    Answer::Refused(format!("it did not start: {}", reply["failed"]))
                }
                Ok(reply) => {
                    if let Some(new) = node(&reply["started"], &new) {
                        town.learn(new);
                    }
                    Answer::Accepted(reply.clone())
                }
                Err(Failure::Refused(why)) => Answer::Refused(why.clone()),
                Err(why) => Answer::Unknown(format!("{why:?}")),
            };
            town.answer(order, answer);
        }
    }

    /// What the user wrote in the App's bar in this Project.
    async fn asks(&self) -> Value {
        let list = self.0.app.ask("ask.list", json!({})).await;
        list.unwrap_or_default()
    }

    /// The Messages of this Project.
    pub async fn list(&self) -> Value {
        let list = self.0.app.ask("message.list", json!({})).await;
        list.unwrap_or_default()
    }

    async fn order(&self, id: OrderId, method: &str, params: Value) {
        let town = &self.0;
        for attempt in 0..5 {
            if attempt > 0 {
                town.stage.pause(LOOK).await;
                if !town.app.served().await || self.sees(id).await {
                    return;
                }
                town.ledger.borrow_mut().give_again(id);
                town.tell(
                    Note::new(YOU, "see that it did not arrive, and give it again").order(id),
                );
            }
            let answer = match town.app.call(method, params.clone()).await {
                Ok(reply) => Answer::Accepted(reply),
                Err(Failure::Refused(why)) => Answer::Refused(why),
                Err(Failure::Cut(why)) => Answer::Unknown(why),
                Err(Failure::Away) => Answer::Refused(AWAY.to_owned()),
            };
            let (says, done) = match &answer {
                Answer::Refused(why) => (format!("does not take it: {}", plain(why)), why != AWAY),
                Answer::Unknown(why) => (format!("gives no answer: {}", plain(why)), false),
                _ => ("takes it".to_owned(), true),
            };
            town.tell(Note::new("roundup", says).to(YOU).order(id));
            town.answer(id, answer);
            if done {
                return;
            }
        }
    }

    /// Whether the user can see the order: in the agent's Terminal, or among what roundup says is waiting.
    async fn sees(&self, id: OrderId) -> bool {
        let order = self.0.ledger.borrow().orders[id].clone();
        if !order.reached.is_empty() {
            return true;
        }
        if order.kind == Kind::First {
            // The App shows the agent, with its state; an agent that is there is not started twice.
            let tree = self
                .0
                .app
                .ask("rail.tree", json!({}))
                .await
                .unwrap_or_default();
            return node(&tree, &order.to)
                .is_some_and(|node| !node["attempt"].is_null() && !ended(node));
        }
        if order.kind == Kind::Ask {
            let typed = format!("@{} {}", order.to, order.text);
            return contains(&self.asks().await, "text", &typed.into());
        }
        contains(&self.list().await, "body", &order.text.into())
    }
}

/// Whether the tree says that the agent is not running.
fn ended(node: &Value) -> bool {
    let status = &node["status"];
    let stopped = status["kind"] == "error" || status["label"] == "stopped";
    status["kind"] == "done" || stopped && node["terminal_id"].is_null()
}

/// The node of the tree with this name.
pub fn node<'a>(tree: &'a Value, name: &str) -> Option<&'a Value> {
    match tree {
        Value::Object(fields)
            if fields.get("name").is_some_and(|found| found == name)
                && fields.contains_key("id") =>
        {
            Some(tree)
        }
        Value::Object(fields) => fields.values().find_map(|value| node(value, name)),
        Value::Array(items) => items.iter().find_map(|value| node(value, name)),
        _ => None,
    }
}
