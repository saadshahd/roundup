use contracts::agent::{EndedBy, NodeKind, Ordinal};

use super::*;
use crate::digest::{Seen, Sources};

#[test]
fn asl5_a_sleep_tells_the_parent_nothing() {
    for kind in [Kind::Idle, Kind::Blocked] {
        let door = node("m", NodeKind::Workstream, false, None);
        let mut child = agent_node("a", kind);
        child.base.parent = Some("m".into());
        let live = child.door_mut().unwrap();
        live.attempt = Ordinal::parse("1");
        live.status_revision = Ordinal::parse("1");
        assert!(delivery::takes_now(&child));
        let sources = |nodes| Sources {
            nodes,
            ..Default::default()
        };
        let seen = Seen::default();
        let awake = [door.clone(), child.clone()];
        seen.baseline(&sources(&awake));

        let asleep = child.door_mut().unwrap();
        asleep.can_resume = true;
        asleep.terminal_id = None;
        asleep.ended_by = Some(EndedBy::Asleep);
        asleep.status.as_mut().unwrap().label = agents::ASLEEP.into();
        assert!(!delivery::ended(&child));
        assert!(!delivery::takes_now(&child));
        assert!(seen.changed(&sources(&[door, child])).is_empty());
    }
}
