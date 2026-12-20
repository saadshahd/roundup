use crate::agent::Runs;
use crate::tests::*;
#[tokio::test]
async fn a2703a_prompt_storage_failure_stays_an_error() {
    let watched = Watched::named();
    rusqlite::Connection::open(watched._dir.path().join("agents.db"))
        .unwrap()
        .execute_batch("DROP TABLE nodes")
        .unwrap();
    let error = crate::PromptError::from(
        watched
            .shared
            .prompt("7013", "hello", None, false, false, None)
            .await
            .unwrap_err(),
    );
    assert!(matches!(error, crate::PromptError::Rail(_)));
    let error = rpc::RpcError::from(error);
    assert_eq!(error.code, rpc::code::INTERNAL);
    assert!(
        !error.message.contains("7013") && !error.message.contains("gone"),
        "{error}"
    );
}

#[tokio::test]
async fn a2703a_interrupt_write_failure_uses_rail_name() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("lost write"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut watched = Watched::named();
    let _ = (&mut watched.watcher).await;
    let terminals = std::sync::Arc::new(
        terminal::Terminals::open(watched._dir.path(), rpc::Bus::new())
            .unwrap()
            .with_input_writer(|_| Box::new(Broken)),
    );
    let terminal = terminals
        .spawn(contracts::terminal::SpawnParams {
            cwd: watched._dir.path().to_string_lossy().into_owned(),
            command: Some(vec!["sh".into(), "-c".into(), "sleep 30".into()]),
            env: Default::default(),
            unset: Vec::new(),
            cols: 80,
            rows: 24,
            machine: None,
        })
        .await
        .unwrap();
    std::sync::Arc::get_mut(&mut watched.shared)
        .unwrap()
        .terminals = terminals.clone();
    if let Some(crate::Slot::Running(run)) = watched.shared.runs().slot_mut("7013") {
        run.set_terminal_id(terminal.id.clone());
    }
    let error = watched.shared.interrupt("7013").await.unwrap_err();
    assert_eq!(error.code, rpc::code::UNKNOWN_OUTCOME);
    assert!(
        error.message.contains("sad") && !error.message.contains("7013"),
        "{error}"
    );
    terminals.kill(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn a2703a_errors_use_rail_names() {
    for case in [
        "missing",
        "ended",
        "closing",
        "starting",
        "idle",
        "interrupted",
        "write",
    ] {
        let watched = Watched::named();
        let shared = &watched.shared;
        let mut receiver = None;
        match case {
            "missing" => {
                shared.runs().forget("7013");
            }
            "closing" => {
                shared.runs().put("7013", crate::Slot::Closing);
            }
            "starting" => {
                shared.mark_starting("7013", contracts::agent::Ordinal::parse("1").unwrap())
            }
            "ended" => {
                if let Some(crate::Slot::Running(run)) = shared.runs().slot_mut("7013") {
                    run.exit();
                }
            }
            "idle" => {
                shared
                    .observe(
                        contracts::Actor::daemon(),
                        "7013",
                        "1",
                        crate::Observation::Signal(serde_json::json!({"hook_event_name":"Stop"})),
                    )
                    .unwrap();
            }
            "interrupted" => {
                let (tx, rx) = tokio::sync::oneshot::channel();
                receiver = Some(rx);
                if let Some(crate::Slot::Running(run)) = shared.runs().slot_mut("7013") {
                    run.wait_for_interrupt(tx);
                }
            }
            _ => {}
        }
        let error = shared.interrupt("7013").await.unwrap_err();
        assert!(
            error.message.contains("sad") && !error.message.contains("7013"),
            "{case}: {error}"
        );
        drop(receiver);
    }
    let watched = Watched::named();
    let error = watched.shared.interrupt("8013").await.unwrap_err();
    assert!(
        error.message.contains("an Agent that is gone") && !error.message.contains("8013"),
        "{error}"
    );
}

#[tokio::test]
async fn a2703a_prompt_errors_use_rail_names() {
    let watched = Watched::named().working();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    let busy = agents.prompt("7013", "hello").await.unwrap_err();
    assert!(matches!(busy, crate::PromptError::Busy { .. }));
    assert!(busy.to_string().contains("sad") && !busy.to_string().contains("7013"));
    watched
        .shared
        .stop(contracts::Actor::user(), "7013")
        .await
        .unwrap();
    let stopped = agents.prompt("7013", "hello").await.unwrap_err();
    assert!(matches!(stopped, crate::PromptError::NotFound { .. }));
    assert!(stopped.to_string().contains("sad") && !stopped.to_string().contains("7013"));
    let gone = agents.prompt("8013", "hello").await.unwrap_err();
    assert!(gone.to_string().contains("an Agent that is gone"));
    assert!(!gone.to_string().contains("8013"));
}
