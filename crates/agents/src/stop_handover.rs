use serde_json::Value;

use super::*;

#[derive(Clone, Debug)]
pub enum StopRead {
    Off,
    Malformed,
    Turn(StopTurn),
}

#[derive(Clone, Debug)]
pub struct StopTurn {
    pub turn: String,
    pub continued: bool,
    pub block: fn(&str) -> Value,
}

pub fn stop_fields(payload: &Value) -> Value {
    const SHORT: usize = 64;
    let kept = payload
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, value)| match value {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(text) => text.len() <= SHORT,
            _ => false,
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(kept)
}

pub fn stop_turn(payload: &Value) -> Option<StopTurn> {
    [models::Adapter::Codex, models::Adapter::Agy]
        .into_iter()
        .find_map(|adapter| match adapter.read_stop(payload) {
            StopRead::Turn(stop) => Some(stop),
            _ => None,
        })
}

impl Agents {
    pub fn read_stop(&self, id: &str, attempt: &str, payload: &Value) -> StopRead {
        let Ok(agent) = crate::rail::agent_id(id) else {
            return StopRead::Off;
        };
        let engine = self
            .shared
            .rail()
            .node(agent)
            .ok()
            .and_then(|node| node.engine());
        let Ok(adapter) = models::adapter(engine.as_deref()) else {
            return StopRead::Off;
        };
        let mut runs = self.shared.runs();
        let Some(Slot::Running(run)) = runs.slot_mut(id) else {
            return StopRead::Off;
        };
        if run.attempt() != attempt
            || !run.side_channel_open()
            || run.ended()
            || run.closing()
            || run.relaunching()
        {
            return StopRead::Off;
        }
        let read = adapter.read_stop(payload);
        if matches!(read, StopRead::Malformed) {
            run.trip_side_channel();
            log::warn!("agents: {id}: Stop payload without its turn fields; typing only");
        }
        read
    }
}

#[cfg(test)]
#[path = "stop_handover_tests.rs"]
mod tests;
