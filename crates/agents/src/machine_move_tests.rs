use contracts::agent::{NodeKind, Worktree};

use super::refusal;
use crate::rail::{Rail, agent_id};

#[test]
fn mc89_cannot_move_without_a_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let mut rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    let door = rail
        .insert(NodeKind::Workstream, "door", None, None)
        .unwrap();
    let shared = rail.insert(NodeKind::Agent, "shared", None, None).unwrap();
    let own = rail.insert(NodeKind::Agent, "own", None, None).unwrap();
    let worktree = Worktree {
        path: "/w/agent-3".into(),
        branch: "roundup/agent-3".into(),
        base: "main".into(),
        adopted: false,
    };
    rail.set_worktree(agent_id(&own.id).unwrap(), &worktree, None)
        .unwrap();
    let refused = |id: &str| {
        let node = rail.node(agent_id(id).unwrap()).unwrap();
        refusal(&node, true, Some("box")).map(|err| err.message)
    };
    for id in [&door.id, &shared.id] {
        let message = refused(id).unwrap();
        assert!(message.starts_with("cannot_move"), "{message}");
    }
    assert_eq!(refused(&own.id), None);
}
