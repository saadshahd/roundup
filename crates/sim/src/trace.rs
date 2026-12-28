use serde_json::{Value, json};
use std::time::Duration;

#[derive(Default)]
pub struct Trace {
    pub events: Vec<Value>,
}

pub struct Note<'a> {
    pub who: &'a str,
    pub text: &'a str,
    pub phase: Option<&'static str>,
}

impl Trace {
    pub fn add(&mut self, at: Duration, note: &Note) {
        let mut event = json!({"t_ms": at.as_millis() as u64, "who": note.who, "text": note.text});
        if let Some(phase) = note.phase {
            event["phase"] = phase.into();
        }
        let after = self
            .events
            .partition_point(|other| other["t_ms"].as_u64() <= event["t_ms"].as_u64());
        self.events.insert(after, event);
    }
}
