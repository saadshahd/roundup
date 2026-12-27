use crate::ledger::Kind;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Default)]
pub struct Trace {
    pub events: Vec<Value>,
}

pub struct Note<'a> {
    pub who: &'a str,
    pub to: Option<&'a str>,
    pub text: String,
    pub order: Option<usize>,
    pub phase: Option<&'static str>,
    pub bad: bool,
}

impl<'a> Note<'a> {
    pub fn new(who: &'a str, text: impl Into<String>) -> Self {
        Self {
            who,
            to: None,
            text: text.into(),
            order: None,
            phase: None,
            bad: false,
        }
    }

    pub fn to(self, to: &'a str) -> Self {
        Self {
            to: Some(to),
            ..self
        }
    }

    pub fn order(self, order: usize) -> Self {
        Self {
            order: Some(order),
            ..self
        }
    }
}

pub fn order_name(id: usize) -> String {
    format!("o{}", id + 1)
}

impl Trace {
    pub fn add(&mut self, at: Duration, note: Note) {
        let mut event = json!({"t_ms": at.as_millis() as u64, "who": note.who});
        let fields = [
            ("to", note.to.map(Value::from)),
            ("text", Some(Value::from(note.text))),
            ("order", note.order.map(|id| Value::from(order_name(id)))),
            ("phase", note.phase.map(Value::from)),
            ("bad", note.bad.then_some(Value::from(true))),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                event[name] = value;
            }
        }
        let after = self
            .events
            .partition_point(|other| other["t_ms"].as_u64() <= event["t_ms"].as_u64());
        self.events.insert(after, event);
    }
}

pub fn given(kind: Kind, to: &str, text: &str) -> String {
    match kind {
        Kind::First => format!("starts {to}: \"{text}\""),
        Kind::Prompt | Kind::Ask | Kind::Note | Kind::Urgent => format!("tells {to}: \"{text}\""),
        Kind::Question => format!("asks {to}: \"{text}\""),
        Kind::Answer => format!("answers {to}: \"{text}\""),
        Kind::Wake => format!("asks roundup: \"{text}\""),
        Kind::Report => format!("reports to {to}: \"{text}\""),
    }
}
