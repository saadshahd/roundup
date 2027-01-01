use super::*;
use crate::tests::*;

#[tokio::test]
async fn u7191d_resume_cleanup_frees_after_a_failure() {
    for (failure, freed) in [
        ("core_closed: the core closed", true),
        ("core_silent: no answer", false),
    ] {
        let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let id = running_agent(&shared, None);
        let agents = owner_agents(shared, dir.path())
            .with_resume_effect(move |_, _| Err(RpcError::internal(failure)));
        let shared = agents.shared.clone();
        {
            let mut runs = shared.runs();
            let Some(Slot::Running(old)) = runs.take(&id) else {
                panic!("running_agent leaves a Running slot");
            };
            runs.put(
                &id,
                Slot::ResumeCleanup {
                    old: Some(Box::new(old)),
                    attempt: contracts::agent::Ordinal::parse("1").unwrap(),
                    terminal_id: "1".into(),
                    pending: true,
                    error: RpcError::internal("failed"),
                },
            );
        }
        let (done, result) = watch::channel(None);
        Shared::finish_cleanup(
            shared.clone(),
            id.clone(),
            "1".into(),
            RpcError::internal("resume failed"),
            done,
        )
        .await;
        assert!(matches!(&*result.borrow(), Some(Err(_))));
        let runs = shared.runs();
        if freed {
            assert!(matches!(runs.slot(&id), Some(Slot::Running(_))));
        } else {
            assert!(matches!(
                runs.slot(&id),
                Some(Slot::ResumeCleanup { pending: false, .. })
            ));
        }
    }
}

fn ctx(bus: Bus) -> Ctx {
    Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
    }
}

#[tokio::test]
async fn a2693a_stop_failure_launches_nothing() {
    let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared
        .rail()
        .allocate_attempt(crate::rail::agent_id(&id).unwrap())
        .unwrap();
    shared
        .rail()
        .save_conversation(
            crate::rail::agent_id(&id).unwrap(),
            "11111111-1111-1111-1111-111111111111",
            &dir.path().to_string_lossy(),
        )
        .unwrap();
    let launches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let launched = launches.clone();
    let agents = owner_agents(shared, dir.path())
        .with_terminal_kills(|_| async { Err(RpcError::internal("kill failed")) })
        .with_resume_effect(move |_, _| {
            launched.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
    let error = agents
        .resume(
            &ctx(bus),
            &id,
            Some(contracts::agent::ResumeMode::Yolo),
            None,
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("kill failed"), "{error}");
    assert_eq!(launches.load(Ordering::SeqCst), 0);
    assert!(agents.shared.terminals.list().await.is_empty());
    let runs = agents.shared.runs();
    assert!(matches!(runs.slot(&id), Some(Slot::Running(run)) if !run.yolo()));
}

#[tokio::test]
async fn a2693a_a_stop_or_removal_claim_refuses_an_explicit_resume() {
    for remove in [false, true] {
        let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let id = running_agent(&shared, None);
        shared
            .rail()
            .allocate_attempt(crate::rail::agent_id(&id).unwrap())
            .unwrap();
        shared
            .rail()
            .save_conversation(
                crate::rail::agent_id(&id).unwrap(),
                "11111111-1111-1111-1111-111111111111",
                &dir.path().to_string_lossy(),
            )
            .unwrap();
        let (entered, mut entries) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(tokio::sync::Notify::new());
        let released = release.clone();
        let agents = owner_agents(shared, dir.path()).with_terminal_kills(move |_| {
            let entered = entered.clone();
            let release = released.clone();
            async move {
                entered.send(()).unwrap();
                release.notified().await;
                Ok(())
            }
        });
        let shared = agents.shared.clone();
        let ending = async {
            if remove {
                shared.remove(Actor::user(), &id).await
            } else {
                shared.stop(Actor::user(), &id).await
            }
        };
        tokio::pin!(ending);
        tokio::select! {
            entry = entries.recv() => entry.unwrap(),
            result = &mut ending => panic!("ending completed before release: {result:?}"),
        }
        let error = agents
            .resume(
                &ctx(bus),
                &id,
                Some(contracts::agent::ResumeMode::Yolo),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, code::CONFLICT);
        assert!(error.message.contains("stopping"), "{error}");
        assert_eq!(
            agents
                .shared
                .rail()
                .node(crate::rail::agent_id(&id).unwrap())
                .unwrap()
                .attempt()
                .as_deref(),
            Some("1")
        );
        assert!(agents.shared.terminals.list().await.is_empty());
        release.notify_one();
        ending.await.unwrap();
        assert_eq!(
            agents
                .shared
                .rail()
                .node(crate::rail::agent_id(&id).unwrap())
                .is_err(),
            remove
        );
    }
}
