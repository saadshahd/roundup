use std::sync::Arc;

use contracts::Kind;
use contracts::agent::{InstructionState, Order, Ordinal, RailVisibility, SpawnRole};
use serde_json::Value;

use crate::Observation;

fn recorded(event: &str) -> Value {
    let text = match event {
        "SessionStart" => include_str!("recorded/session_start.json"),
        "PreInvocation" => include_str!("recorded/pre_invocation.json"),
        other => panic!("no recording of {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn start_agy_with_order(shared: &crate::Shared, prompt: &str) -> (String, Ordinal, Vec<String>) {
    let (id, attempt) = {
        let mut rail = shared.rail();
        let node = rail
            .insert_agent(crate::rail::NewAgent {
                name: "agy-child",
                work: Some(&Order::work(prompt)),
                visibility: RailVisibility::Shown,
                role: Some(SpawnRole::Job),
                engine: Some("agy"),
                ..Default::default()
            })
            .unwrap();
        let agent = crate::rail::agent_id(&node.id).unwrap();
        let attempt = rail.allocate_attempt(agent).unwrap();
        let rev = rail.order_revision(agent).unwrap().unwrap();
        let del = rail
            .prepare_instruction(&rev, &attempt, prompt, true)
            .unwrap();
        rail.stamp_instruction(&del, 0).unwrap();
        (node.base.id, attempt)
    };
    shared.mark_starting(&id, attempt.clone());
    let prompts = crate::core::State::of(shared)
        .finish_starting(&id, &attempt, |named| {
            crate::agent::Run::starting(
                crate::models::Adapter::Agy,
                Arc::clone(&shared.clock),
                attempt.clone(),
                "term-agy".into(),
                "/".into(),
                Some(prompt.to_owned()),
                true,
                named,
            )
        })
        .unwrap();
    (id, attempt, prompts)
}

#[tokio::test(start_paused = true)]
async fn ay8_the_first_pre_invocation_submits_the_opening_prompt_without_a_write() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    for (event, prompt) in [("PreInvocation", "build it"), ("SessionStart", "second")] {
        let (id, attempt, prompts) = start_agy_with_order(&shared, prompt);
        assert!(prompts.is_empty(), "no second inbox write");
        assert_eq!(
            shared.node(&id).unwrap().status().map(|s| s.kind),
            Some(Kind::Working)
        );
        let agent = crate::rail::agent_id(&id).unwrap();
        assert_eq!(
            shared.rail().instructions(agent, "/").unwrap().deliveries[0].state,
            InstructionState::Prepared
        );
        shared
            .observe(
                contracts::Actor::daemon(),
                &id,
                &attempt,
                Observation::Signal(recorded(event)),
            )
            .unwrap();
        let del = &shared.rail().instructions(agent, "/").unwrap().deliveries[0];
        assert_eq!(
            (del.state, del.cause.as_deref()),
            (InstructionState::Submitted, None)
        );
    }
    assert!(shared.rail().undelivered_prompts().unwrap().is_empty());
}

#[tokio::test]
async fn a8473s_the_first_signal_of_a_launch_prompt_saves_the_status() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let (id, attempt, _) = start_agy_with_order(&shared, "build it");
    let owners = shared.rail_view.data_dir.join("owners");
    std::fs::create_dir_all(&owners).unwrap();
    let record = owners.join(format!("{id}.json"));
    let at_start = serde_json::json!({"attempt": attempt, "core_id": "t1", "cwd": "/",
        "cols": 80, "rows": 24, "program": "agy"});
    std::fs::write(&record, at_start.to_string()).unwrap();

    let took = Observation::Signal(recorded("PreInvocation"));
    let daemon = contracts::Actor::daemon();
    shared.observe(daemon, &id, &attempt, took).unwrap();

    let kept: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(kept["status"]["kind"], "working");
}

#[tokio::test(start_paused = true)]
async fn ay8_an_agy_child_that_never_starts_still_leaves_prepared_with_a_cause() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let shared = Arc::new_cyclic(|me| {
        let mut inner = Arc::try_unwrap(shared).ok().unwrap();
        inner.me = me.clone();
        inner
    });
    let (id, attempt, prompts) = start_agy_with_order(&shared, "never started");
    assert!(prompts.is_empty());
    shared.bound_first_prompt(&id, &attempt, 0);
    tokio::task::yield_now().await;
    tokio::time::advance(crate::FIRST_PROMPT_BOUND + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    settle_bound(&shared, &id).await;
    let agent = crate::rail::agent_id(&id).unwrap();
    let del = &shared.rail().instructions(agent, "/").unwrap().deliveries[0];
    assert_eq!(del.state, InstructionState::Uncertain);
    assert!(del.cause.as_deref().is_some_and(|cause| !cause.is_empty()));
    assert!(
        shared
            .rail()
            .undelivered_prompts()
            .unwrap()
            .iter()
            .any(|(a, _)| a == &id)
    );
}

#[tokio::test(start_paused = true)]
async fn hu140_a_bound_that_passes_with_no_signal_tells_never_started() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let shared = Arc::new_cyclic(|me| {
        let mut inner = Arc::try_unwrap(shared).ok().unwrap();
        inner.me = me.clone();
        inner
    });
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&told);
    let _ = shared.events.stall.set(Arc::new(move |id, cause| {
        sink.lock().unwrap().push((id.to_owned(), cause));
    }));
    let (id, attempt, _) = start_agy_with_order(&shared, "never started");
    shared.bound_first_prompt(&id, &attempt, 0);
    tokio::task::yield_now().await;
    tokio::time::advance(crate::FIRST_PROMPT_BOUND + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    settle_bound(&shared, &id).await;
    for _ in 0..10 {
        shared.on_core("test", |_| ()).await;
        tokio::task::yield_now().await;
    }
    assert_eq!(
        *told.lock().unwrap(),
        [(id, contracts::extension::StallCause::NeverStarted)]
    );
}

fn delivery_state(shared: &crate::Shared, id: &str) -> InstructionState {
    let agent = crate::rail::agent_id(id).unwrap();
    shared.rail().instructions(agent, "/").unwrap().deliveries[0].state
}

#[tokio::test(start_paused = true)]
async fn ay13_a_first_tool_signal_without_pre_invocation_submits_the_opening_prompt() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    for event in ["PreToolUse", "PostToolUse"] {
        let (id, attempt, _) = start_agy_with_order(&shared, event);
        let mut payload = recorded("PreInvocation");
        payload["hookEventName"] = event.into();
        payload["modelName"] = "gemini-4-neon-high".into();
        shared
            .observe(
                contracts::Actor::daemon(),
                &id,
                &attempt,
                Observation::Signal(payload),
            )
            .unwrap();
        assert_eq!(delivery_state(&shared, &id), InstructionState::Submitted);
    }
}

#[tokio::test(start_paused = true)]
async fn ay13_a_working_osc_report_submits_the_opening_prompt() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let (id, attempt, _) = start_agy_with_order(&shared, "go");
    let status = |kind| contracts::Status {
        kind,
        label: "x".into(),
        since: 1,
        finished: "0".into(),
        waiting: None,
    };
    shared
        .observe(
            contracts::Actor::daemon(),
            &id,
            &attempt,
            Observation::Program {
                status: status(Kind::Idle),
                blocked: None,
            },
        )
        .unwrap();
    assert_eq!(delivery_state(&shared, &id), InstructionState::Prepared);
    shared
        .observe(
            contracts::Actor::daemon(),
            &id,
            &attempt,
            Observation::Program {
                status: status(Kind::Working),
                blocked: None,
            },
        )
        .unwrap();
    assert_eq!(delivery_state(&shared, &id), InstructionState::Submitted);
}

#[tokio::test(start_paused = true)]
async fn ay13_a_non_default_model_spawn_sends_the_parent_no_undelivered_message() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let (id, attempt, _) = start_agy_with_order(&shared, "go");
    let mut payload = recorded("PreInvocation");
    payload["hookEventName"] = "PostToolUse".into();
    payload["modelName"] = "gemini-4-neon-high".into();
    shared
        .observe(
            contracts::Actor::daemon(),
            &id,
            &attempt,
            Observation::Signal(payload),
        )
        .unwrap();
    assert!(shared.rail().undelivered_prompts().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn sd4_a_receipt_after_the_bound_submits_and_clears_the_undelivered_cause() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
    let shared = Arc::new_cyclic(|me| {
        let mut inner = Arc::try_unwrap(shared).ok().unwrap();
        inner.me = me.clone();
        inner
    });
    let (id, attempt, _) = start_agy_with_order(&shared, "late receipt");
    shared.bound_first_prompt(&id, &attempt, 0);
    tokio::task::yield_now().await;
    tokio::time::advance(crate::FIRST_PROMPT_BOUND + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    settle_bound(&shared, &id).await;
    assert_eq!(delivery_state(&shared, &id), InstructionState::Uncertain);
    shared
        .observe(
            contracts::Actor::daemon(),
            &id,
            &attempt,
            Observation::Signal(recorded("PreInvocation")),
        )
        .unwrap();
    assert_eq!(delivery_state(&shared, &id), InstructionState::Submitted);
    assert!(shared.rail().undelivered_prompts().unwrap().is_empty());
}

async fn settle_bound(shared: &Arc<crate::Shared>, id: &str) {
    for _ in 0..50 {
        shared.on_core("test", |_| ()).await;
        tokio::task::yield_now().await;
        if delivery_state(shared, id) == InstructionState::Uncertain {
            return;
        }
    }
}
