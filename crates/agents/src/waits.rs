use contracts::agent::{Wait, WaitKind};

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
