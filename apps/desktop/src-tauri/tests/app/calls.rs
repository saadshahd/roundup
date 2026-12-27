#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::panic, clippy::indexing_slicing)]

use super::*;
use desktop::handle_run_event;
use std::sync::Mutex;
use tauri::RunEvent;

#[test]
fn s2_rpc_ping_answers_pong() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (_app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);

    let reply = pong(invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "daemon.ping", "params": null }),
    ));

    assert_eq!(reply, Ok(json!(true)));
}

#[test]
fn s2_a_call_that_fails_in_the_daemon_fails_with_the_daemons_code_and_message() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (_app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);
    let direct = tauri::async_runtime::block_on(async {
        let client = rpc::Client::connect(&fx.real_daemon_socket())
            .await
            .unwrap();
        client
            .request("todo.get", json!({ "id": 99 }))
            .await
            .unwrap_err()
    });

    let error = invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "todo.get", "params": { "id": 99 } }),
    )
    .unwrap_err();

    assert_eq!(
        error,
        json!({ "code": direct.code, "message": direct.message })
    );
    assert_eq!(error["code"], code::NOT_FOUND);
}

#[test]
fn s2_events_the_daemon_emits_in_one_burst_arrive_on_the_stream_in_order() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);
    let (page, received) = event_page();
    tauri::async_runtime::block_on(app.state::<AppState>().subscribe(
        &fx.project.display().to_string(),
        page,
        None,
    ))
    .unwrap();

    tauri::async_runtime::block_on(async {
        let client = rpc::Client::connect(&fx.real_daemon_socket())
            .await
            .unwrap();
        for n in 0..BURST {
            client
                .request("todo.create", json!({ "title": n.to_string() }))
                .await
                .unwrap();
        }
    });

    let titles: Vec<String> = (0..BURST)
        .map(|_| received.recv_timeout(WAIT).unwrap())
        .map(|event| {
            assert_eq!(event["name"], "todo.created");
            event["data"]["title"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        titles,
        (0..BURST).map(|n| n.to_string()).collect::<Vec<_>>()
    );
}

#[test]
fn s2_subscribe_through_ipc_takes_a_stream_argument_and_answers_the_head() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (_app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);

    let subscribed = invoke(
        &webview,
        "subscribe",
        json!({ "path": fx.project.display().to_string(), "stream": "s" }),
    );
    let misnamed = invoke(
        &webview,
        "subscribe",
        json!({ "path": fx.project.display().to_string(), "events": "s" }),
    );

    assert_eq!(subscribed, Ok(json!(0)));
    assert!(misnamed.is_err());
}

#[test]
fn oe14_only_the_window_that_subscribed_reads_the_stream() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let other = WebviewWindowBuilder::new(&app, "other", WebviewUrl::default())
        .build()
        .unwrap();
    open(&webview, &fx.project);
    let path = fx.project.display().to_string();
    invoke(
        &webview,
        "subscribe",
        json!({ "path": path, "stream": "s" }),
    )
    .unwrap();
    invoke(
        &webview,
        "rpc",
        json!({ "path": path, "method": "todo.create", "params": { "title": "mine" } }),
    )
    .unwrap();

    let read = json!({ "stream": "s", "batch": 0 });
    let refused = invoke(&other, "stream_read", read.clone()).unwrap_err();
    assert_eq!(refused["message"], "this window has no stream s");
    let InvokeResponseBody::Raw(batch) = respond(&webview, "stream_read", read).unwrap() else {
        panic!("a batch is raw bytes")
    };
    let event: Value = serde_json::from_slice(&batch[9..]).unwrap();
    assert_eq!(event["data"]["title"], "mine");
}

#[test]
fn s2_a_second_subscribe_replaces_the_first() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);
    let (first, first_received) = event_page();
    let (second, second_received) = event_page();
    let state = app.state::<AppState>();
    tauri::async_runtime::block_on(state.subscribe(&fx.project.display().to_string(), first, None))
        .unwrap();
    tauri::async_runtime::block_on(state.subscribe(
        &fx.project.display().to_string(),
        second,
        None,
    ))
    .unwrap();

    invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "todo.create", "params": { "title": "only" } }),
    )
    .unwrap();

    second_received.recv_timeout(WAIT).unwrap();
    assert!(first_received.try_recv().is_err());
}

#[test]
fn s2_before_a_project_is_open_rpc_and_subscribe_fail_at_once_with_conflict() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    let (app, webview) = app(fx.config.clone(), None);

    let call = invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "daemon.ping", "params": null }),
    );
    let subscribe = tauri::async_runtime::block_on(app.state::<AppState>().subscribe(
        &fx.project.display().to_string(),
        page(drop),
        None,
    ));

    assert_eq!(call.unwrap_err()["code"], code::CONFLICT);
    let error = subscribe.unwrap_err();
    assert_eq!(error.code, code::CONFLICT);
    assert!(error.message.contains("no Project is open"));
}

#[test]
fn a7505b_a_blank_project_path_says_open_a_project_first() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    let (_app, webview) = app(fx.config.clone(), None);

    let error = invoke(
        &webview,
        "rpc",
        json!({ "path": "", "method": "daemon.ping", "params": null }),
    )
    .unwrap_err();

    let message = error["message"].as_str().unwrap();
    assert!(message.contains("Open a Project first"), "{message}");
    assert!(
        !message.contains("at ") && !message.contains("writable"),
        "{message}"
    );
}

#[test]
fn s3_when_the_app_exits_the_daemons_stdin_closes() {
    let fx = Fixture::new("{link}\ncat > /dev/null\ntouch '{dir}/stdin-closed'");
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);
    let marker = fx.dir.path().join("stdin-closed");
    assert!(!marker.exists());

    handle_run_event(app.handle(), &RunEvent::Exit);

    eventually("the Daemon seeing its stdin close", || marker.exists());
}

#[test]
fn s3_when_the_daemon_exits_on_its_own_the_webview_gets_daemon_exited_with_its_code() {
    let fx = Fixture::new("{link}\nread go < '{dir}/go'\nexit 7");
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);

    fx.release();

    assert_eq!(
        exited.recv_timeout(WAIT).unwrap(),
        json!({ "path": fx.project.display().to_string(), "code": 7, "recovery": "waiting" })
    );
}

#[test]
fn s3_a_daemon_ended_by_a_signal_has_a_null_code() {
    let fx = Fixture::new("{link}\nread go < '{dir}/go'\nkill -9 $$");
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);

    fx.release();

    assert_eq!(
        exited.recv_timeout(WAIT).unwrap(),
        json!({ "path": fx.project.display().to_string(), "code": null, "recovery": "waiting" })
    );
}

#[test]
fn s3_after_the_daemon_exits_rpc_fails_with_internal() {
    let fx = Fixture::new("{link}\nread go < '{dir}/go'\nexit 0");
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    exited.recv_timeout(WAIT).unwrap();

    let error = invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "daemon.ping", "params": null }),
    )
    .unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
}

#[test]
fn s1_the_webview_may_listen_for_daemon_exited_through_the_real_capabilities() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    let (_app, webview) = real_context_app(fx.config.clone());

    let listen = invoke(
        &webview,
        "plugin:event|listen",
        json!({ "event": "daemon-exited", "target": { "kind": "Any" }, "handler": 7 }),
    );

    let event_id = listen.expect("the capability grants core:event:allow-listen");
    let unlisten = invoke(
        &webview,
        "plugin:event|unlisten",
        json!({ "event": "daemon-exited", "eventId": event_id }),
    );
    assert_eq!(unlisten, Ok(Value::Null));
}

#[test]
fn s1_a_failed_roundup_project_start_exits_non_zero_without_panicking() {
    let fx = Fixture::new("echo 'cannot open the database' >&2\nexit 3");
    let exits = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&exits);
    let mut app = build(
        mock_builder(),
        fx.config.clone(),
        Some(fx.project.clone()),
        move |_, code| recorded.lock().unwrap().push(code),
    )
    .build(mock_context(noop_assets()))
    .unwrap();

    #[allow(deprecated)]
    app.run_iteration(|_, _| {});

    eventually("the refused start's exit", || {
        !exits.lock().unwrap().is_empty()
    });
    assert_eq!(*exits.lock().unwrap(), [1]);
}

#[test]
fn s1_a_socket_path_of_103_bytes_is_accepted_and_104_is_rejected() {
    let socket_name_len = "/roundup-1.sock".len();
    let dir_of = |socket_len: usize| {
        PathBuf::from(format!("/{}", "d".repeat(socket_len - socket_name_len - 1)))
    };

    let accepted = Config::locate(None, Path::new("/a/roundup"), &dir_of(103), 1).unwrap();
    let rejected = Config::locate(None, Path::new("/a/roundup"), &dir_of(104), 1);

    assert_eq!(accepted.socket.as_os_str().len(), 103);
    assert!(rejected.is_err());
}

#[test]
fn s1_a_project_path_ending_in_dotdot_is_named_after_the_directory_it_reaches() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (_app, webview) = app(fx.config.clone(), None);
    let through_dotdot = fx.project.join("..");

    let opened = invoke(&webview, "open_project", path_arg(&through_dotdot)).unwrap();

    let reached = fx.dir.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(opened["name"], reached);
}

#[test]
fn cr11076a_a_refused_daemon_connection_names_project_and_operation() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    fx.serve_real_daemon();
    let (_app, webview) = app(fx.config.clone(), None);
    open(&webview, &fx.project);
    let socket = fx.real_daemon_socket();
    std::fs::remove_file(&socket).unwrap();
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    let path = fx.project.display().to_string();
    let parent = fx.dir.path().display().to_string();
    let calls = [
        (
            "subscribe",
            "subscribe to events",
            json!({ "path": path, "stream": "events" }),
        ),
        (
            "terminal_output",
            "stream Terminal output",
            json!({ "path": path, "id": "1", "stream": "output" }),
        ),
        (
            "action_serve",
            "take requests",
            json!({ "path": path, "stream": "requests", "registration": "r" }),
        ),
        (
            "link_read",
            "read a link",
            json!({ "path": path, "url": "https://example.com" }),
        ),
    ];

    for (cmd, operation, args) in calls {
        let error = invoke(&webview, cmd, args).unwrap_err();
        let message = error["message"].as_str().unwrap();

        assert_eq!(error["code"], code::INTERNAL, "{cmd}");
        assert!(message.contains("my-project"), "{cmd}: {message}");
        assert!(message.contains(operation), "{cmd}: {message}");
        assert!(
            message.contains("Daemon is not running"),
            "{cmd}: {message}"
        );
        assert!(!message.contains(&parent), "{cmd}: {message}");
        assert_ne!(message, "Connection refused (os error 111)", "{cmd}");
    }
}
