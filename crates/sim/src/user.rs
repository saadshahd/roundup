use crate::app::Failure;
use crate::ledger::{Answer, Kind, OrderId};
use crate::model::contains;
use crate::town::{Act, Town, YOU};
use crate::trace::{Note, plain};
use serde_json::{Value, json};
use std::rc::Rc;

const AWAY: &str = "roundup is not running";

const LOOK: std::ops::Range<u64> = 5_000..20_000;

#[derive(Clone)]
pub struct User(pub Rc<Town>);

impl User {
    pub async fn open_workstream(&self, name: &str, text: &str, then: Vec<Act>) -> Option<String> {
        let town = &self.0;
        let mut id = None;
        while id.is_none() {
            town.app.served().await.then_some(())?;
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
        let start = json!({"id": id, "prompt": text});
        self.order(order, "rail.startDoor", start).await;
        Some(id)
    }

    pub async fn find(&self, name: &str) -> Option<String> {
        let tree = self.0.app.ask("rail.tree", json!({})).await.ok()?;
        node(&tree, name).and_then(|node| node["id"].as_str().map(str::to_owned))
    }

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
            let Some(button) = start_button(node) else {
                return tried > 0;
            };
            town.tell(
                Note::new(YOU, format!("see that {name} has stopped, and resume it")).to(name),
            );
            if let Err(Failure::Refused(why)) =
                town.app.call(button, json!({"id": node["id"]})).await
            {
                town.tell(Note::new("roundup", format!("does not resume {name}: {why}")).to(YOU));
            }
            town.stage.pause(LOOK).await;
        }
        true
    }

    pub async fn see_to(&self, names: &[&str]) -> bool {
        let mut any = false;
        for name in names {
            if self.resume(name).await {
                let number = self.0.ledger.borrow().orders.len();
                let text = format!("{name}, please go on where you stopped ({number}).");
                self.prompt(name, &text, vec![Act::Work(1, 5)]).await;
                any = true;
            }
        }
        any
    }

    pub async fn prompt(&self, name: &str, text: &str, then: Vec<Act>) -> Option<OrderId> {
        self.resume(name).await;
        let id = self.find(name).await?;
        let order = self.0.give(YOU, name, Kind::Prompt, text, then);
        self.order(order, "agent.prompt", json!({"id": id, "text": text}))
            .await;
        Some(order)
    }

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

    async fn list(&self) -> Value {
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

    async fn sees(&self, id: OrderId) -> bool {
        let order = self.0.ledger.borrow().orders[id].clone();
        if !order.reached.is_empty() {
            return true;
        }
        if order.kind == Kind::First {
            let tree = self
                .0
                .app
                .ask("rail.tree", json!({}))
                .await
                .unwrap_or_default();
            return node(&tree, &order.to)
                .is_some_and(|node| !node["attempt"].is_null() && !ended(node));
        }
        contains(&self.list().await, "body", &order.text.into())
    }
}

fn ended(node: &Value) -> bool {
    let status = &node["status"];
    let stopped = status["kind"] == "error" || status["label"] == "stopped";
    status["kind"] == "done" || stopped && node["terminal_id"].is_null()
}

fn start_button(node: &Value) -> Option<&'static str> {
    if node["kind"] == "workstream" {
        let started = !node["attempt"].is_null();
        let stopped = ended(node) || node["terminal_id"].is_null();
        return (started && stopped).then_some("rail.startDoor");
    }
    (ended(node) && node["can_resume"] == true).then_some("agent.resume")
}

fn node<'a>(tree: &'a Value, name: &str) -> Option<&'a Value> {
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
