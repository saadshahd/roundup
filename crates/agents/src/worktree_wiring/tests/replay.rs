use super::*;

#[tokio::test]
async fn u2875c_concurrent_replay_preserves_names_homes_and_removed_sources() {
    let (dir, agents, _) = fixture();
    let (a, b) = tokio::join!(
        agents.prepare_closed("same", "first", dir.path(), RETAINED, None),
        agents.prepare_closed("same", "second", dir.path(), RETAINED, None)
    );
    let ids = a.unwrap();
    assert_eq!(b.unwrap(), ids);
    let other = agents
        .shared
        .rail()
        .insert(NodeKind::Workstream, "new Home", None, None)
        .unwrap();
    agents
        .shared
        .rail()
        .rename(crate::rail::agent_id(&ids.0).unwrap(), "user Workstream")
        .unwrap();
    agents
        .shared
        .rail()
        .rename(crate::rail::agent_id(&ids.1).unwrap(), "user Agent")
        .unwrap();
    agents
        .shared
        .rail()
        .move_node(
            crate::rail::agent_id(&ids.1).unwrap(),
            Some(crate::rail::agent_id(&other.id).unwrap()),
            0,
        )
        .unwrap();
    let agents = reopen(agents);
    assert_eq!(
        agents
            .prepare_closed("same", "replacement", dir.path(), b"invalid", None)
            .await
            .unwrap(),
        ids
    );
    assert_eq!(agents.shared.node(&ids.0).unwrap().name, "user Workstream");
    let node = agents.shared.node(&ids.1).unwrap();
    assert_eq!(node.name, "user Agent");
    assert_eq!(node.parent, Some(other.base.id));
    agents
        .shared
        .rail()
        .remove(crate::rail::agent_id(&ids.1).unwrap())
        .unwrap();
    assert_eq!(
        agents
            .prepare_closed("same", "replacement", dir.path(), b"invalid", None)
            .await
            .unwrap(),
        ids
    );
    assert!(agents.shared.node(&ids.1).is_err());
    assert_eq!(agents.shared.rail().tree().unwrap().len(), 3);
}

#[tokio::test]
async fn u2875c_source_identity_belongs_to_one_project() {
    let (first, a, _) = fixture();
    let (second, b, _) = fixture();
    let (_, one) = a
        .prepare_closed("same source", "one", first.path(), RETAINED, None)
        .await
        .unwrap();
    let (_, two) = b
        .prepare_closed("same source", "two", second.path(), RETAINED, None)
        .await
        .unwrap();
    let one = a
        .shared
        .rail()
        .conversation(crate::rail::agent_id(&one).unwrap())
        .unwrap()
        .unwrap();
    let two = b
        .shared
        .rail()
        .conversation(crate::rail::agent_id(&two).unwrap())
        .unwrap()
        .unwrap();
    assert_ne!(one.0, two.0);
    assert_ne!(one.1, two.1);
    assert_eq!(a.shared.rail().tree().unwrap().len(), 3);
    assert_eq!(b.shared.rail().tree().unwrap().len(), 3);
}

#[tokio::test]
async fn u2875b_publication_refuses_a_worktree_without_recorded_readiness() {
    let (dir, agents, _) = fixture();
    let (_, agent) = agents
        .shared
        .rail()
        .reserve_closed("unready", "hidden")
        .unwrap();
    let (cwd, made) = agents
        .provision_worktree(&agent, dir.path())
        .await
        .unwrap()
        .unwrap();
    let (id, copy) = agents
        .launcher
        .prepare_conversation(&cwd, RETAINED)
        .unwrap();
    agents.shared.rail().closed_copy("unready", &copy).unwrap();
    agents.launcher.write_conversation(&copy).unwrap();
    agents
        .shared
        .rail()
        .save_conversation(
            crate::rail::agent_id(&agent).unwrap(),
            &id,
            &cwd.to_string_lossy(),
        )
        .unwrap();
    assert!(agents.shared.rail().publish_closed("unready").is_err());
    assert!(agents.shared.node(&agent).is_err());
    agents
        .shared
        .rail()
        .set_worktree(
            crate::rail::agent_id(&agent).unwrap(),
            &contracts::agent::Worktree {
                path: made.path.to_string_lossy().into_owned(),
                branch: made.branch,
                base: made.base,
                adopted: false,
            },
            made.location.as_ref(),
        )
        .unwrap();
    agents.shared.rail().publish_closed("unready").unwrap();
    assert!(agents.shared.node(&agent).unwrap().can_resume());
}

#[tokio::test]
async fn u2875c_failed_source_cannot_undo_a_published_source() {
    let (dir, agents, _) = fixture();
    let published = agents
        .prepare_closed("good", "good", dir.path(), RETAINED, None)
        .await
        .unwrap();
    let saved = agents
        .shared
        .rail()
        .conversation(crate::rail::agent_id(&published.1).unwrap())
        .unwrap()
        .unwrap();
    assert!(
        agents
            .prepare_closed("bad", "bad", dir.path(), b"broken\n", None)
            .await
            .is_err()
    );
    let agents = reopen(agents);
    assert!(agents.shared.node(&published.1).unwrap().can_resume());
    assert!(
        agents
            .launcher
            .record_conversation(Path::new(&saved.1), &saved.0)
            .is_ok()
    );
    assert_eq!(agents.shared.rail().tree().unwrap().len(), 3);
    assert!(agents.shared.rail().closed_source("bad").unwrap().is_none());
    assert_eq!(
        git(dir.path(), &["branch", "--list", "roundup/*"])
            .lines()
            .count(),
        1
    );
}
