use crate::program::Program;
use crate::town::{Act, Town};
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

pub struct Use {
    pub id: u64,
    pub input: Value,
}

pub trait Hands {
    async fn before(&self, used: &Use) -> Vec<Act>;
    async fn after(&self, used: &Use, response: Value) -> Vec<Act>;
}

pub struct Model {
    pub town: Rc<Town>,
    agent: String,
    pub program: Program,
}

impl Model {
    pub fn new(town: Rc<Town>, agent: String, program: Program) -> Self {
        Self {
            town,
            agent,
            program,
        }
    }

    pub async fn hook(
        &self,
        command: &str,
        limit: u64,
        env: &Value,
        payload: String,
    ) -> Option<Value> {
        let argv = ["sh", "-c", command];
        let limit = Duration::from_secs(limit);
        let printed = self.program.ask(&argv, env, payload, limit).await?;
        serde_json::from_slice(&printed).ok()
    }

    pub fn read(&self, way: &'static str, text: &str) -> Vec<Act> {
        self.town.reach(&self.agent, way, text)
    }

    pub async fn act(&self, hands: &impl Hands, act: Act) -> Vec<Act> {
        match act {
            Act::Work(from, to) => {
                let used = Use {
                    id: self.program.number(),
                    input: json!({"command": "make"}),
                };
                let mut more = hands.before(&used).await;
                self.program.stage.pause(from * 1000..to * 1000).await;
                more.extend(hands.after(&used, json!({"stdout": "ok"})).await);
                more
            }
        }
    }
}
