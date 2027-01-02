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
    let error = watched.shared.interrupt("7013", false).await.unwrap_err();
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
        let error = shared.interrupt("7013", false).await.unwrap_err();
        assert!(
            error.message.contains("sad") && !error.message.contains("7013"),
            "{case}: {error}"
        );
        drop(receiver);
    }
    let watched = Watched::named();
    let error = watched.shared.interrupt("8013", false).await.unwrap_err();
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

fn plugin_on(
    watched: &Watched,
    replies: Vec<&'static str>,
) -> (
    std::path::PathBuf,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    use std::io::{BufRead, Write};
    let socket = crate::opencode::inbox_socket(
        |name| std::env::var_os(name),
        &watched.shared.rail_view.data_dir,
        crate::id::AgentId::parse("7013").unwrap(),
    )
    .unwrap();
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    std::fs::set_permissions(
        socket.parent().unwrap(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    let _ = std::fs::remove_file(&socket);
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let taken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = taken.clone();
    crate::lane::thread("test", move || {
        for reply in replies {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            (&stream).write_all(reply.as_bytes()).unwrap();
        }
    })
    .unwrap();
    (socket, taken)
}

fn opencode_agent(working: bool) -> (Watched, crate::Agents) {
    let watched = if working {
        Watched::named().working()
    } else {
        Watched::named()
    };
    rusqlite::Connection::open(watched._dir.path().join("agents.db"))
        .unwrap()
        .execute("UPDATE nodes SET engine = 'opencode' WHERE id = 7013", [])
        .unwrap();
    if !working {
        watched
            .shared
            .observe(
                contracts::Actor::daemon(),
                "7013",
                "1",
                crate::Observation::Signal(serde_json::json!({"hook_event_name": "Stop"})),
            )
            .unwrap();
    }
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    (watched, agents)
}

const ACK_12: &str = "{\"ok\":true,\"id\":\"msg_rup_x_12\"}\n";

#[tokio::test]
async fn op6_only_a_ready_opencode_agent_is_handed_a_message() {
    let (watched, agents) = opencode_agent(false);
    let (socket, taken) = plugin_on(&watched, vec![ACK_12]);
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Delivered
    );
    assert_eq!(taken.load(std::sync::atomic::Ordering::SeqCst), 1);
    let _ = std::fs::remove_file(socket);

    let (watched, agents) = opencode_agent(true);
    let (socket, taken) = plugin_on(&watched, vec![ACK_12]);
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Typed
    );
    assert_eq!(taken.load(std::sync::atomic::Ordering::SeqCst), 0);
    let _ = std::fs::remove_file(socket);

    let watched = Watched::named();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    let (socket, taken) = plugin_on(&watched, vec![ACK_12]);
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Typed
    );
    assert_eq!(taken.load(std::sync::atomic::Ordering::SeqCst), 0);
    let _ = std::fs::remove_file(socket);
}

#[tokio::test]
async fn op5_an_unacked_plugin_is_off_for_the_rest_of_the_attempt() {
    let (watched, agents) = opencode_agent(false);
    let (socket, taken) = plugin_on(
        &watched,
        vec!["{\"ok\":false,\"error\":\"boom\"}\n", ACK_12],
    );
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Unacked("boom".into())
    );
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Typed
    );
    assert_eq!(taken.load(std::sync::atomic::Ordering::SeqCst), 1);
    let _ = std::fs::remove_file(socket);
}

#[tokio::test]
async fn op6_a_message_waits_until_the_order_of_the_launch_is_in() {
    let (watched, agents) = opencode_agent(false);
    watched.shared.runs().put(
        "7013",
        crate::Slot::Running(crate::Run::starting(
            crate::models::Adapter::OpenCode,
            watched.shared.clock.clone(),
            contracts::agent::Ordinal::parse("1").unwrap(),
            "1".into(),
            "/".into(),
            Some("the first order".into()),
            false,
            true,
        )),
    );
    let observe = |observation| {
        watched
            .shared
            .observe(contracts::Actor::daemon(), "7013", "1", observation)
            .unwrap();
    };
    let rests = || crate::Observation::Program {
        status: contracts::Status {
            kind: contracts::Kind::Idle,
            label: String::new(),
            since: 0,
            waiting: None,
            finished: Default::default(),
        },
        blocked: None,
    };
    let (socket, taken) = plugin_on(&watched, vec![ACK_12]);
    observe(rests());
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Typed
    );
    assert!(matches!(
        agents.prompt("7013", crate::Steer::Message("hi")).await,
        Err(crate::PromptError::Busy { .. })
    ));
    assert_eq!(taken.load(std::sync::atomic::Ordering::SeqCst), 0);

    observe(crate::Observation::Signal(serde_json::json!({
        "type": "chat.message", "input": {"sessionID": "ses_x"},
        "output": {"message": {"role": "user"}, "parts": [{"type": "text", "text": "the first order"}]},
    })));
    observe(rests());
    assert_eq!(
        agents.hand_over("7013", 12, "hi").await,
        crate::Handover::Delivered
    );
    let _ = std::fs::remove_file(socket);
}
