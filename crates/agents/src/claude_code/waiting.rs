use std::collections::HashSet;

use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;

use super::status_label::permission_label;
use crate::stop_judge;

pub(super) enum Pending {
    Permission { ask: String, keys: bool },
    Ask(String),
    Other(String),
}

#[derive(Default)]
pub(super) struct Source {
    pub pending: Option<Pending>,
    pub declared: Option<Weight>,
    pub order_title: Option<String>,
    pub last_prompt: Option<String>,
    logged: HashSet<&'static str>,
}

impl Source {
    pub fn permission(&mut self, payload: &Value) {
        if payload["tool_name"].as_str().is_none_or(str::is_empty) {
            self.log_once("a PermissionRequest names no tool");
            return;
        }
        let question = payload
            .pointer("/tool_input/questions/0/question")
            .and_then(Value::as_str)
            .is_some_and(|question| !question.trim().is_empty());
        self.pending = Some(Pending::Permission {
            ask: permission_label(payload),
            keys: !question,
        });
    }

    pub fn raised(&mut self, event: Option<&str>, payload: &Value, label: &str) {
        match event {
            Some("PermissionRequest") => self.permission(payload),
            Some("Elicitation") => self.pending = Some(Pending::Other(label.to_owned())),
            _ => {}
        }
    }

    pub fn ask(&mut self, label: &str) {
        self.pending = Some(Pending::Ask(label.to_owned()));
    }

    pub fn set_order(&mut self, title: Option<String>) -> Option<Status> {
        self.order_title = title;
        None
    }

    pub fn declare(&mut self, status: &mut Option<Status>, weight: Weight) -> Option<Status> {
        self.declared = Some(weight);
        let status = status.as_mut()?;
        let record = status.waiting.as_mut()?;
        if record.weight == weight {
            return None;
        }
        record.weight = weight;
        Some(status.clone())
    }

    pub fn remember_prompt(&mut self, payload: &Value) {
        self.last_prompt = first_line(payload["prompt"].as_str().unwrap_or_default());
    }

    pub fn record(&mut self, kind: Kind) -> Option<Box<WaitingRecord>> {
        let pending = self.pending.take();
        if kind != Kind::NeedsYou {
            self.declared = None;
            return None;
        }
        let pending = pending?;
        let (ask, keys, default, stop) = match pending {
            Pending::Permission { ask, keys } => (
                Some(ask),
                keys.then(|| vec!["y".to_owned(), "n".to_owned()]),
                Weight::Quick,
                false,
            ),
            Pending::Ask(label) => (
                Some(stop_judge::question(&label).to_owned()),
                None,
                Weight::Deep,
                true,
            ),
            Pending::Other(label) => (Some(label), None, Weight::Deep, false),
        };
        Some(Box::new(WaitingRecord {
            weight: self.declared.unwrap_or(default),
            stop,
            ask: ask.and_then(|ask| crate::closing::readable(&ask)),
            keys,
            was_doing: self
                .order_title
                .as_deref()
                .and_then(first_line)
                .or_else(|| self.last_prompt.clone()),
        }))
    }

    fn log_once(&mut self, cause: &'static str) {
        if self.logged.insert(cause) {
            log::warn!("agents: {cause}; the wait carries no record");
        }
    }
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(80).collect())
}
