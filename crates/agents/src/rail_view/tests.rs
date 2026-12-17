use std::sync::Arc;

use crate::Slot;
use crate::agent::Runs;
use crate::tests::*;

const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";

fn saved_transcript(
    dir: &tempfile::TempDir,
    shared: &crate::Shared,
    id: &str,
) -> (std::path::PathBuf, std::path::PathBuf) {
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
        .join(format!("{CONVERSATION}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{}\n").unwrap();
    shared
        .rail()
        .save_conversation(
            crate::rail::agent_id(id).unwrap(),
            CONVERSATION,
            &cwd.to_string_lossy(),
        )
        .unwrap();
    (path, cwd)
}

#[test]
fn a2681a_stopping_attempt_hides_parts() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let (_, cwd) = saved_transcript(&dir, &shared, &id);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    shared.read_transcript(&id, CONVERSATION, &cwd);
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
fn dc9841a_a_changed_transcript_updates_the_door_row_and_the_rail_reads_it() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let (path, cwd) = saved_transcript(&dir, &shared, &id);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    assert!(shared.read_transcript(&id, CONVERSATION, &cwd));
    let row = |shared: &crate::Shared| {
        let runs = shared.runs();
        let agent = runs.agent(&id).unwrap();
        agent
            .facts
            .transcript
            .as_ref()
            .unwrap()
            .read
            .overview()
            .cloned()
    };
    let parsed = shared.rail_view.launcher.overview_bytes_parsed();
    let line = "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":4242}}}\n";
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    std::io::Write::write_all(&mut file, line.as_bytes()).unwrap();
    assert!(shared.read_transcript(&id, CONVERSATION, &cwd));
    assert_eq!(
        shared.rail_view.launcher.overview_bytes_parsed() - parsed,
        line.len() as u64
    );
    assert_eq!(row(&shared).unwrap().used, Some(4242));
    assert_eq!(shared.node(&id).unwrap().overview().cloned(), row(&shared));
}

#[test]
fn u5151d_a_failed_resume_reads_as_a_user_action() {
    let [wait, stop] = [true, false].map(super::resume_cleanup_label);
    assert!(wait.contains("wait") && stop.contains("stop"));
    for label in [wait, stop] {
        assert!(label.ends_with("resume again") && !label.contains("cleanup"));
    }
}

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
            route_reason: None,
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
fn ms1_a_second_rail_tree_does_not_rerun_undelivered_prompts() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, _) = refused_first_prompt(&shared);
    let first = shared.undelivered_prompts();
    assert_eq!(
        first.get(&id).map(String::as_str),
        Some("the session refused it")
    );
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
fn ms1_prepare_instruction_drops_the_superseded_refused_prompt() {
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

#[test]
fn lc30_a_relaunched_job_reports_its_instruction() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, delivery) = refused_first_prompt(&shared);
    let mut rail = shared.rail();
    let agent = crate::rail::agent_id(&id).unwrap();
    rail.instruction_state(&delivery, contracts::agent::InstructionState::Submitted)
        .unwrap();
    let first = rail.node(agent).unwrap().attempt().unwrap();
    let second = rail.allocate_attempt(agent).unwrap();
    rail.carry_instructions(agent, first.as_str(), second.as_str())
        .unwrap();
    let carried = rail.instructions(agent, "p").unwrap();
    assert!(
        carried
            .deliveries
            .iter()
            .all(|d| d.attempt == second.as_str())
    );
}
