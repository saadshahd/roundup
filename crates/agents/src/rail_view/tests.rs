use std::sync::Arc;

use crate::Slot;
use crate::agent::Runs;
use crate::tests::*;

#[test]
fn a2681a_stopping_attempt_hides_parts() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let conversation = "11111111-1111-1111-1111-111111111111";
    let cwd = dir.path().canonicalize().unwrap();
    let key: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let path = dir
        .path()
        .join("projects")
        .join(key)
        .join(format!("{conversation}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "{}\n").unwrap();
    shared
        .rail()
        .save_conversation(
            crate::rail::agent_id(&id).unwrap(),
            conversation,
            &cwd.to_string_lossy(),
        )
        .unwrap();
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    shared
        .rail_view
        .launcher
        .refresh_overview(&cwd, conversation);
    assert!(
        shared.node(&id).unwrap().overview().is_some(),
        "fixture must have visible parts before stopping"
    );
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.begin_closing();
    }
    assert!(shared.node(&id).unwrap().overview().is_none());
}

#[test]
fn u5151d_a_failed_resume_reads_as_a_user_action() {
    let [wait, stop] = [true, false].map(super::resume_cleanup_label);
    assert!(wait.contains("wait") && stop.contains("stop"));
    for label in [wait, stop] {
        assert!(label.ends_with("resume again") && !label.contains("cleanup"));
    }
}

/// An Agent with one first delivery the Daemon refused, as the id and the delivery.
fn refused_first_prompt(shared: &crate::Shared) -> (String, String) {
    let mut rail = shared.rail();
    let node = rail
        .insert_agent(crate::rail::NewAgent {
            name: "refused",
            parent: None,
            work: Some(&contracts::agent::Order::work("build it")),
            start_attribution: None,
            visibility: contracts::agent::RailVisibility::Shown,
            spawn_prompt: None,
            spawner: None,
            role: Some(contracts::agent::SpawnRole::Job),
            engine: None,
            model: None,
            effort: None,
            mode_prompt: None,
            pin: None,
            machine: None,
        })
        .unwrap();
    let agent = crate::rail::agent_id(&node.id).unwrap();
    let attempt = rail.allocate_attempt(agent).unwrap();
    let revision = rail.order_revision(agent).unwrap().unwrap();
    let delivery = rail
        .prepare_instruction(&revision, &attempt, "build it", true)
        .unwrap();
    rail.refuse_instruction(&delivery, "the session refused it")
        .unwrap();
    (node.base.id, delivery)
}

#[test]
fn sp8684k_a_read_at_an_unchanged_revision_is_not_another_query() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, _) = refused_first_prompt(&shared);
    let first = shared.undelivered_prompts();
    assert_eq!(
        first.get(&id).map(String::as_str),
        Some("the session refused it")
    );
    // A change the revision does not announce is seen only by a read of the store.
    rusqlite::Connection::open(dir.path().join("agents.db"))
        .unwrap()
        .execute(
            "UPDATE instruction_deliveries SET state='submitted', cause=NULL",
            [],
        )
        .unwrap();
    assert_eq!(shared.undelivered_prompts(), first, "read from memory");
}

#[test]
fn sp8684k_a_change_the_revision_announces_is_read_again() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, delivery) = refused_first_prompt(&shared);
    assert!(shared.undelivered_prompts().contains_key(&id));
    shared
        .rail()
        .instruction_state(&delivery, contracts::agent::InstructionState::Submitted)
        .unwrap();
    assert!(shared.undelivered_prompts().is_empty());
}

#[test]
fn sp8684k_a_newer_delivery_supersedes_the_refused_one() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, _) = refused_first_prompt(&shared);
    assert!(shared.undelivered_prompts().contains_key(&id));
    let mut rail = shared.rail();
    let agent = crate::rail::agent_id(&id).unwrap();
    let attempt = rail.allocate_attempt(agent).unwrap();
    let revision = rail.order_revision(agent).unwrap().unwrap();
    rail.prepare_instruction(&revision, &attempt, "again", false)
        .unwrap();
    drop(rail);
    assert!(shared.undelivered_prompts().is_empty());
}
