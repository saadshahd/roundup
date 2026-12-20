#![allow(clippy::too_many_lines)]

use super::*;

#[tokio::test(start_paused = true)]
async fn a5556c_start_paths_require_explicit_input() {
    for (kind, parent, restart) in [
        (NodeKind::Workstream, false, false),
        (NodeKind::Agent, false, false),
        (NodeKind::Agent, true, false),
        (NodeKind::Workstream, false, true),
        (NodeKind::Agent, false, true),
    ] {
        let (_dir, _bus, shared) = tests::shared_over_temp_dir(Arc::new(|| 0));
        let mut rail = shared.rail();
        let home = rail
            .insert(NodeKind::Workstream, "Home", None, None)
            .unwrap();
        let node = rail
            .insert_ordered(
                kind,
                "Waiting",
                parent.then_some(home.id.as_str()),
                None,
                restart.then_some(&Order::work("stored order")),
                None,
            )
            .unwrap();
        if restart {
            let mut earlier = Run::starting(
                models::Adapter::ClaudeCode,
                Arc::new(|| 0),
                contracts::agent::Ordinal::parse("1").unwrap(),
                "old".into(),
                "/".into(),
                None,
                true,
                false,
            );
            shared.apply(Some(&mut rail), &mut earlier, &mut Facts::default(), &node.id, &Actor::user(),
                Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"earlier request"})), None).unwrap();
            assert!(earlier.input_started());
            shared.runs().put(&node.id, Slot::Running(earlier));
        }
        let prompt = order::first_input(
            None,
            node.work().as_ref(),
            None,
            None,
            rail.order_revision(crate::rail::agent_id(&node.id).unwrap())
                .unwrap()
                .is_some(),
            if restart { "2" } else { "1" },
        );
        let mut run = Run::starting(
            models::Adapter::ClaudeCode,
            Arc::new(|| 0),
            contracts::agent::Ordinal::parse("1").unwrap(),
            "none".into(),
            "/".into(),
            prompt,
            true,
            false,
        );
        for observation in [
            Observation::Signal(serde_json::json!({"hook_event_name":"SessionStart"})),
            Observation::Title("✳ ready".into()),
            Observation::Tick,
            Observation::Signal(serde_json::json!({"hook_event_name":"Stop"})),
            Observation::Tick,
        ] {
            let (input, _) = shared
                .apply(
                    Some(&mut rail),
                    &mut run,
                    &mut Facts::default(),
                    &node.id,
                    &Actor::daemon(),
                    observation,
                    None,
                )
                .unwrap();
            assert!(input.is_none(), "automatic startup input: {input:?}");
            assert!(!run.input_started());
            assert!(run.steer().is_none());
        }
        shared
            .apply(
                Some(&mut rail),
                &mut run,
                &mut Facts::default(),
                &node.id,
                &Actor::user(),
                Observation::Signal(
                    serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"my request"}),
                ),
                None,
            )
            .unwrap();
        assert!(run.input_started());
    }
    // Resume uses its actual promotion seam: a retained order is not fresh input.
    let (_dir, _bus, shared) = tests::shared_over_temp_dir(Arc::new(|| 0));
    let mut rail = shared.rail();
    let node = rail
        .insert_ordered(
            NodeKind::Agent,
            "Resumed",
            None,
            None,
            Some(&Order::work("retained")),
            None,
        )
        .unwrap();
    let mut earlier = Run::starting(
        models::Adapter::ClaudeCode,
        Arc::new(|| 0),
        contracts::agent::Ordinal::parse("1").unwrap(),
        "old".into(),
        "/".into(),
        None,
        true,
        false,
    );
    shared.apply(Some(&mut rail), &mut earlier, &mut Facts::default(), &node.id, &Actor::user(),
        Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"earlier request"})), None).unwrap();
    assert!(earlier.input_started());
    shared.runs().put(&node.id, Slot::Running(earlier));
    let (done, _completion) = oneshot::channel();
    let conversation = "00000000-0000-4000-8000-000000000001";
    let mut runs = HashMap::from([(
        crate::id::AgentId::parse(&node.id).unwrap(),
        Agent {
            facts: Facts::default(),
            slot: Slot::Resuming {
                mode: contracts::agent::ResumeMode::default(),
                attempt: contracts::agent::Ordinal::parse("2").unwrap(),
                since: 0,
                old: None,
                conversation_id: conversation.into(),
                fork: false,
                cwd: "/".into(),
                prompt: None,
                starred: true,
                terminal_id: Some("fixture".into()),
                parked: VecDeque::new(),
                done,
            },
        },
    )]);
    let (input, _) = shared.finish_resuming(Some(&mut rail), &mut runs, &node.id, Actor::daemon(),
        serde_json::json!({"hook_event_name":"SessionStart","source":"resume","session_id":conversation})).unwrap();
    assert!(input.is_none());
    let Some(Agent {
        slot: Slot::Running(run),
        facts,
    }) = runs.agent_mut(&node.id)
    else {
        panic!("resume was not promoted")
    };
    assert!(!run.input_started());
    shared
        .apply(
            Some(&mut rail),
            run,
            facts,
            &node.id,
            &Actor::user(),
            Observation::Signal(
                serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"continue"}),
            ),
            None,
        )
        .unwrap();
    assert!(run.input_started());
    let work = Order::work("build");
    assert_eq!(
        order::first_input(None, Some(&work), Some("details"), None, true, "1"),
        Some("build\n\nDetails:\ndetails".into())
    );
    for words in ["saved opening", "new Ask", "creation prompt"] {
        assert_eq!(
            order::first_input(Some(words.into()), None, None, None, false, "1"),
            Some(words.into())
        );
    }
}
