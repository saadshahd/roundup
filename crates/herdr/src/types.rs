use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Machine {
    pub name: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Machine {
    pub fn dial_host(&self) -> String {
        let via = self
            .rest
            .get("via")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match self.rest.get("target").and_then(Value::as_str) {
            Some(target) if !via => target.to_owned(),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hello {
    pub generation: u64,
    pub version: String,
    #[serde(default)]
    pub methods: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ev {
    Data(bytes::Bytes),
    Resize(u16, u16),
    Close(Value),
}
