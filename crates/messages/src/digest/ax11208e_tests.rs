use super::tests::*;
use super::*;
use contracts::message::Message;
use contracts::{Actor, ActorKind};

fn aged_last(seen: &Seen, told: &[Message], now: i64) -> String {
    let clock: crate::Clock = std::sync::Arc::new(move || now);
    seen.set_clock(clock);
    let nodes = rail();
    let from = sources(&nodes, &[], &[], told);
    let m = Actor {
        kind: ActorKind::Agent,
        id: "m".into(),
        parent: None,
    };
    match &seen.ask(&m, "m", &from).unwrap().children[0] {
        DigestItem::Child(entry) => entry.last.clone(),
        DigestItem::More { .. } => unreachable!(),
    }
}

#[test]
fn ax11208e_a_digest_last_line_carries_its_age() {
    let seen = Seen::default();
    let told = [sent(1_000, "a", "m", "built it")];
    assert_eq!(
        aged_last(&seen, &told, 1_000 + 30_000),
        "built it (just now)"
    );
    assert_eq!(
        aged_last(&seen, &told, 1_000 + 3 * 60_000),
        "built it (3m ago)"
    );
    assert_eq!(
        aged_last(&seen, &told, 1_000 + 2 * 3_600_000),
        "built it (2h ago)"
    );
}

#[test]
fn ax11208e_a_digest_last_line_is_replaced_with_its_new_age_when_the_child_moves_on() {
    let seen = Seen::default();
    let mut told = vec![sent(1_000, "a", "m", "old line")];
    assert_eq!(
        aged_last(&seen, &told, 1_000 + 2 * 3_600_000),
        "old line (2h ago)"
    );
    told.push(sent(1_000 + 2 * 3_600_000 - 120_000, "a", "m", "new line"));
    assert_eq!(
        aged_last(&seen, &told, 1_000 + 2 * 3_600_000),
        "new line (2m ago)"
    );
}
