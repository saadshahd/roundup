use serde_json::Value;

struct Note {
    id: u64,
    door: String,
    child: String,
    held_at: i64,
    started: bool,
    act: Option<(String, i64)>,
}

#[derive(Default)]
pub(crate) struct Held {
    next: u64,
    notes: Vec<Note>,
}

fn names(params: &Value, child: &str) -> bool {
    ["id", "to"]
        .iter()
        .any(|field| params.get(field).and_then(Value::as_str) == Some(child))
        || params
            .get("ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(child)))
}

impl Held {
    pub(crate) fn hold(&mut self, door: &str, child: &str, now: i64) {
        self.next += 1;
        log::info!(
            "held farewell digest: door={door} child={child} note={} held_ms=0",
            self.next
        );
        self.notes.push(Note {
            id: self.next,
            door: door.to_owned(),
            child: child.to_owned(),
            held_at: now,
            started: false,
            act: None,
        });
    }

    pub(crate) fn act(&mut self, door: &str, method: &str, params: &Value, now: i64) {
        if !matches!(method, "agent.send" | "message.send" | "agent.stop")
            && !method.starts_with("todo.")
        {
            return;
        }
        for note in &mut self.notes {
            let on_child = method.starts_with("todo.") || names(params, &note.child);
            if note.door == door && note.act.is_none() && on_child {
                note.act = Some((method.to_owned(), now));
            }
        }
    }

    pub(crate) fn turn_started(&mut self, door: &str) {
        for note in self.notes.iter_mut().filter(|note| note.door == door) {
            note.started = true;
        }
    }

    pub(crate) fn turn_ended(&mut self, door: &str, now: i64) {
        self.notes.retain(|note| {
            if note.door != door || !note.started {
                return true;
            }
            let (act, delay) = match &note.act {
                Some((method, at)) => (method.as_str(), at - note.held_at),
                None => ("none", now - note.held_at),
            };
            log::info!(
                "released farewell digest: door={} child={} note={} held_ms={} act={act} act_delay_ms={delay}",
                note.door,
                note.child,
                note.id,
                now - note.held_at,
            );
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Held;
    use serde_json::json;

    #[test]
    fn dtc7_the_first_act_on_the_held_child_is_the_one_logged() {
        let mut held = Held::default();
        held.hold("door", "kid", 10);
        held.act("door", "message.send", &json!({"to":"other"}), 20);
        held.act("door", "agent.send", &json!({"id":"kid"}), 30);
        held.act("door", "agent.stop", &json!({"id":"kid"}), 40);
        assert_eq!(held.notes[0].act, Some(("agent.send".to_owned(), 30)));
        held.turn_started("door");
        held.turn_ended("door", 50);
        assert!(held.notes.is_empty());
    }
}
