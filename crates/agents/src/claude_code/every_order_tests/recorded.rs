//! `recorded.txt` holds what Claude Code 2.1.357 sent in 38 played sessions, one a line,
//! as event names only. The world must be able to send each of them, in that order.

use std::collections::BTreeSet;

use super::world::{Act, Limits, SPIN, Sent, World};

const RECORDED: &str = include_str!("recorded.txt");

const LIMITS: Limits = Limits {
    helpers: 2,
    shell: true,
    reopens: false,
    interrupt_hook: true,
    reports: false,
};

fn seen_as(sent: &Sent) -> Option<String> {
    let payload = match sent {
        Sent::Title(title) if *title == SPIN => return Some("spin".into()),
        Sent::Title(_) => return Some("star".into()),
        Sent::Hook(payload) => payload,
        _ => return None,
    };
    let field = |name: &str| payload[name].as_str().map(str::to_owned);
    let who = field("agent_id").map_or("main".into(), |id| match id.as_str() {
        "helper-0" => "helper1".to_owned(),
        _ => "helper2".to_owned(),
    });
    let event = field("hook_event_name")?;
    let more = field("tool_name")
        .or(field("source"))
        .or(field("reason"))
        .map_or(String::new(), |more| format!(":{more}"));
    (event != "PostCompact").then(|| format!("{event}:{who}{more}"))
}

fn follows(world: &World, line: &[&str], tried: &mut BTreeSet<(usize, String)>) -> usize {
    if line.is_empty() || !tried.insert((line.len(), format!("{world:?}"))) {
        return line.len();
    }
    let own = [Act::Settles, Act::Message, Act::RoundupStops, Act::Closed];
    let mut left = line.len();
    for act in world.acts(LIMITS) {
        if own.contains(&act) {
            continue;
        }
        let mut next = world.clone();
        let sent: Vec<String> = next.act(act, LIMITS).iter().filter_map(seen_as).collect();
        if line.len() >= sent.len() && sent.iter().zip(line).all(|(sent, seen)| sent == seen) {
            left = left.min(follows(&next, &line[sent.len()..], tried));
        }
        if left == 0 {
            break;
        }
    }
    left
}

#[test]
fn u8030c_the_world_can_send_every_recorded_order() {
    let stuck: Vec<String> = RECORDED
        .lines()
        .filter_map(|line| {
            let (session, sent) = line.split_once(": ")?;
            let sent: Vec<&str> = sent.split(' ').collect();
            let left = follows(&World::new(LIMITS), &sent, &mut BTreeSet::new());
            (left > 0).then(|| format!("{session}: no act sends {:?}", &sent[sent.len() - left..]))
        })
        .collect();
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}
