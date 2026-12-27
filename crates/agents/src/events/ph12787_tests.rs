use std::sync::Arc;

use contracts::Actor;
use serde_json::json;

use crate::agent;
use crate::agent::Runs;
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

fn stop_jobs(
    shared: &crate::Shared,
    run: &mut Run,
    id: &str,
) -> (
    Result<crate::events::Applied, rpc::RpcError>,
    Vec<crate::events::Job>,
) {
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
    (applied, later)
}

fn stop(
    shared: &crate::Shared,
    run: &mut Run,
    id: &str,
) -> (Result<crate::events::Applied, rpc::RpcError>, usize) {
    let (applied, later) = stop_jobs(shared, run, id);
    (applied, later.len())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ph12787_a_queued_prompt_is_released_when_a_stop_effect_fails() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (sender, mut steered) = tokio::sync::mpsc::channel(8);
    let mut shared = Arc::try_unwrap(shared).ok().expect("one holder of Shared");
    shared.channel_wait = false;
    shared.wiring = crate::Quiet::default()
        .with_inbox(move |id, text| drop(sender.try_send((id, text))))
        .shared();
    let shared = Arc::new_cyclic(|me| {
        shared.me = me.clone();
        shared
    });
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
    shared.runs().put(&id, crate::Slot::Running(queued_run()));
    let db = refuse_rail_writes(dir.path());
    let (applied, later) = stop_jobs(&shared, &mut run, &id);
    db.execute_batch("DROP TRIGGER fail_write").unwrap();

    assert!(applied.is_err());
    assert!(steered.try_recv().is_err());

    shared.events.later.push(later);
    let running = Arc::clone(&shared);
    crate::lane::Lane::new(1)
        .blocking(move || running.run_later())
        .await;
    let first = tokio::time::timeout(std::time::Duration::from_secs(5), steered.recv())
        .await
        .unwrap();
    assert_eq!(first, Some((id.clone(), "fix the build".to_string())));
    assert!(steered.try_recv().is_err());

    let (applied, _) = stop(&shared, &mut run, &id);
    assert_eq!(applied.unwrap().0, None);
}
