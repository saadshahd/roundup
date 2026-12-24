use contracts::Kind;
use contracts::agent::{RailNode, Wait, WaitKind};

const SCRIPTS: [&str; 9] = ["sh", "bash", "zsh", "py", "js", "mjs", "ts", "rb", "pl"];

fn script_name(command: &str) -> Option<&str> {
    command
        .split_whitespace()
        .filter(|word| !word.starts_with('-') && !word.contains('='))
        .map(|word| word.trim_matches(['\'', '"']))
        .filter_map(|word| word.rsplit('/').next())
        .find(|name| {
            name.rsplit_once('.')
                .is_some_and(|(stem, ext)| !stem.is_empty() && SCRIPTS.contains(&ext))
        })
}

#[must_use]
pub fn shell(index: usize, command: &str, started: i64) -> Wait {
    Wait {
        id: format!("shell:{index}"),
        kind: WaitKind::Shell,
        name: script_name(command).unwrap_or("shell").to_owned(),
        command: Some(command.to_owned()),
        endable: false,
        since: Some(started),
    }
}

#[must_use]
pub fn kind_apart_from_wakes(node: &RailNode) -> Option<Kind> {
    let door = node.door()?;
    let kind = door.status.as_ref()?.kind;
    let only_wakes =
        !door.waits.is_empty() && door.waits.iter().all(|wait| wait.kind == WaitKind::Wake);
    Some(if kind == Kind::Blocked && only_wakes {
        Kind::Idle
    } else {
        kind
    })
}

#[must_use]
pub fn background_agents(count: usize) -> Option<Wait> {
    let name = match count {
        0 => return None,
        1 => "1 background Agent".to_owned(),
        n => format!("{n} background Agents"),
    };
    Some(Wait {
        id: "background_agents".into(),
        kind: WaitKind::BackgroundAgents,
        name,
        command: None,
        endable: false,
        since: None,
    })
}

#[must_use]
pub fn todo_blocker(todo: u32) -> Wait {
    Wait {
        id: format!("todo:{todo}"),
        kind: WaitKind::TodoBlocker,
        name: format!("#{todo}"),
        command: None,
        endable: false,
        since: None,
    }
}

#[must_use]
pub fn wake(id: u32, first: &str, more: usize, since: i64) -> Wait {
    let name = match more {
        0 => first.to_owned(),
        n => format!("{first} +{n}"),
    };
    Wait {
        id: format!("wake:{id}"),
        kind: WaitKind::Wake,
        name,
        command: None,
        endable: true,
        since: Some(since),
    }
}

#[must_use]
pub fn ask(message: u32, to: &str, since: i64) -> Wait {
    Wait {
        id: format!("ask:{message}"),
        kind: WaitKind::Ask,
        name: to.to_owned(),
        command: None,
        endable: true,
        since: Some(since),
    }
}

#[must_use]
pub fn oldest_first(mut waits: Vec<Wait>) -> Vec<Wait> {
    waits.sort_by_key(|wait| wait.since.unwrap_or(i64::MAX));
    waits
}

pub(crate) fn listed(entry: Option<&crate::Agent>, slot: Option<&crate::Slot>) -> Vec<Wait> {
    let Some(entry) = entry else {
        return Vec::new();
    };
    let mut waits = entry.facts.waits.clone();
    if let Some(crate::Slot::Running(run)) = slot {
        waits.extend(run.view().waits.iter().cloned());
    }
    waits.extend(entry.facts.wait.map(todo_blocker));
    oldest_first(waits)
}

impl crate::Shared {
    /// A33: replace the blockers Agents wait on. A running Agent whose reading changes gets a
    /// new `status_revision` and a Status event.
    pub(crate) fn set_waits(&self, next: std::collections::HashMap<String, u32>) {
        let mut runs = self.runs();
        let mut moved = false;
        for (id, agent) in runs.iter_mut() {
            let wait = next.get(&id.to_string()).copied();
            moved |= self.apply_wait_to(&id.to_string(), agent, wait);
        }
        self.announce_waits(moved);
    }

    /// RC8901h: update the named Agents' open blockers, without cloning or scanning every Agent.
    pub(crate) fn set_changed_waits(&self, changed: &[(String, Option<u32>)]) {
        let mut runs = self.runs();
        let mut moved = false;
        for (wire, wait) in changed {
            if let Some(agent) = crate::id::AgentId::parse(wire).and_then(|id| runs.get_mut(&id)) {
                moved |= self.apply_wait_to(wire, agent, *wait);
            }
        }
        self.announce_waits(moved);
    }

    /// RWE1: `agent.status` carries no waits, so a changed list sends `rail.changed` too; `announce`
    /// holds it until `rail.tree` lists the new waits.
    fn announce_waits(&self, moved: bool) {
        if moved {
            self.announce(crate::Actor::daemon(), crate::EventData::RailChanged);
        }
    }

    pub(crate) fn set_listed_waits(&self, mut next: std::collections::HashMap<String, Vec<Wait>>) {
        let mut moved = false;
        {
            let mut runs = self.runs();
            for (id, agent) in runs.iter_mut() {
                let listed = next.remove(&id.to_string()).unwrap_or_default();
                if agent.facts.waits != listed {
                    agent.facts.waits = listed;
                    moved = true;
                }
            }
        }
        self.announce_waits(moved);
    }
}

impl crate::Agents {
    pub fn set_listed_waits(&self, next: std::collections::HashMap<String, Vec<Wait>>) {
        self.shared.set_listed_waits(next);
    }
}
