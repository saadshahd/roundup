use std::sync::Arc;

use contracts::Actor;
use serde_json::json;

use crate::agent;
use crate::models::Adapter;
use crate::tests::*;
use crate::tool_git::ToolGit;
use crate::{Observation, Run};

fn queued_run() -> Run {
    Run::starting(
        Adapter::ClaudeCode,
        Arc::new(|| 0),
        contracts::agent::Ordinal::parse("1").unwrap(),
        "1".into(),
        "/".into(),
        Some("fix the build".into()),
        true,
        true,
    )
}

fn stop(
    shared: &crate::Shared,
    run: &mut Run,
    id: &str,
) -> (Result<crate::events::Applied, rpc::RpcError>, usize) {
    let mut later = Vec::new();
    let mut rail = shared.rail();
    let mut facts = agent::Facts::default();
    let applied = shared.fold_into(
        Some(&mut rail),
        run,
        &mut facts,
        id,
        &Actor::daemon(),
        Observation::Signal(json!({"hook_event_name": "Stop"})),
        None,
        ToolGit::default(),
        &mut later,
    );
    (applied, later.len())
}

#[test]
fn ph12787_a_queued_prompt_is_released_when_a_stop_effect_fails() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = shared
        .rail()
        .insert(contracts::agent::NodeKind::Agent, "a", None, Some("1"))
        .unwrap()
        .base
        .id;
    let mut clean = queued_run();
    let (applied, _) = stop(&shared, &mut clean, &id);
    assert_eq!(applied.unwrap().0.as_deref(), Some("fix the build"));

    let mut run = queued_run();
    let db = refuse_rail_writes(dir.path());
    let (applied, jobs) = stop(&shared, &mut run, &id);
    db.execute_batch("DROP TRIGGER fail_write").unwrap();

    assert!(applied.is_err());
    assert_eq!(jobs, 2);
    assert_eq!(run.release_prompt(), None);
}
