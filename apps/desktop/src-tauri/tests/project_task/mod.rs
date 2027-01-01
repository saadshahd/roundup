use super::*;

const EXIT_ONCE: &str = "echo x >> '{dir}/starts'\n\
     {link}\n\
     if [ \"$(wc -l < '{dir}/starts')\" -eq 1 ]; then read go < '{dir}/go'; exit 0; fi\n\
     exec cat";

fn open_in_flight(
    app: &App<MockRuntime>,
    project: &Path,
) -> tauri::async_runtime::JoinHandle<Result<desktop::Project, rpc::RpcError>> {
    let handle = app.handle().clone();
    let project = project.to_path_buf();
    tauri::async_runtime::spawn(async move {
        handle
            .state::<AppState>()
            .open_project(&handle, &project)
            .await
    })
}

#[test]
fn s6505a_a_reopen_retires_the_delayed_retry() {
    let mut fx = Fixture::new(EXIT_ONCE);
    fx.config.reopen_waits = [Duration::from_millis(600); 3];
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    assert_eq!(exited.recv_timeout(WAIT).unwrap()["recovery"], "waiting");

    invoke(&webview, "open_project", path_arg(&fx.project)).unwrap();

    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(fx.file("starts").lines().count(), 2);
}

#[test]
fn s6505a_a_failed_user_open_leaves_no_project() {
    let fx = Fixture::new("echo 'boom: no start' >&2\nexit 3");
    let (_app, webview) = app(fx.config.clone(), None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert_eq!(invoke(&webview, "projects", json!({})).unwrap(), json!([]));
    let error = invoke(
        &webview,
        "rpc",
        json!({ "path": fx.project.display().to_string(), "method": "daemon.ping", "params": null }),
    )
    .unwrap_err();
    assert_eq!(error["code"], code::CONFLICT);
}

#[test]
fn s6505a_a_command_to_an_ended_task_is_not_open() {
    let fx = Fixture::new(
        "echo x >> '{dir}/starts'\n\
         if [ \"$(wc -l < '{dir}/starts')\" -eq 1 ]; then {link}; read go < '{dir}/go'; exit 0; fi\n\
         read go < '{dir}/go'\n\
         {link}\n\
         exec cat",
    );
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    exited.recv_timeout(WAIT).unwrap();
    let path = fx.project.display().to_string();
    let reopening = open_in_flight(&app, &fx.project);
    eventually("the reopen to start", || {
        fx.file("starts").lines().count() == 2
    });
    let handle = app.handle().clone();
    let rpc_path = path.clone();
    let calling = tauri::async_runtime::spawn(async move {
        handle
            .state::<AppState>()
            .rpc(&rpc_path, "daemon.ping", Value::Null)
            .await
    });

    app.state::<AppState>().close_project(&path).unwrap();

    let opened =
        tauri::async_runtime::block_on(async { tokio::time::timeout(WAIT, reopening).await })
            .expect("the open settles")
            .unwrap()
            .unwrap_err();
    assert_eq!(opened.code, code::CONFLICT);
    tauri::async_runtime::block_on(async { tokio::time::timeout(WAIT, calling).await })
        .expect("the rpc settles")
        .unwrap()
        .unwrap_err();
    let error = invoke(
        &webview,
        "rpc",
        json!({ "path": path, "method": "daemon.ping", "params": null }),
    )
    .unwrap_err();
    assert_eq!(error["code"], code::CONFLICT);
    assert!(error["message"].as_str().unwrap().contains(&path));
}

#[test]
fn s6505a_an_unconfirmed_project_stops_every_leave() {
    let fx = Fixture::new(
        "ln -s \"{dir}/real-$(basename \"$1\").sock\" \"$RUPD_SOCKET\"\n\
         printf 'rupd-bound abababababababababababababababababababababababababababababababab\\n'\n\
         cat > /dev/null\n\
         touch \"{dir}/stdin-closed-$(basename \"$1\")\"",
    );
    fx.serve_real_daemon_named("my-project");
    let silent = fx.second_project("silent-project");
    super::update_exit::serve_one_answer(fx.dir.path().join("real-silent-project.sock"));
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    open(&webview, &silent);

    let error = invoke(&webview, "exit_for_update", json!({})).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("silent-project")
    );
    assert!(exited.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(!fx.dir.path().join("stdin-closed-my-project").exists());
    assert!(!fx.dir.path().join("stdin-closed-silent-project").exists());
}

#[test]
fn s6505a_close_during_backoff_starts_no_daemon() {
    let mut fx = Fixture::new(EXIT_ONCE);
    fx.config.reopen_waits = [Duration::from_millis(600); 3];
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    assert_eq!(exited.recv_timeout(WAIT).unwrap()["recovery"], "waiting");

    invoke(
        &webview,
        "close_project",
        json!({ "path": fx.project.display().to_string() }),
    )
    .unwrap();

    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(fx.file("starts").lines().count(), 1);
    assert_eq!(invoke(&webview, "projects", json!({})).unwrap(), json!([]));
}

#[test]
fn c11074b_a_closed_connection_starts_the_reopen() {
    use std::io::{BufRead, Write};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::Mutex;

    let mut fx = Fixture::new("echo x >> '{dir}/starts'\n{link}\nexec cat");
    fx.config.reopen_waits = [Duration::from_millis(100); 3];
    let listener = UnixListener::bind(fx.real_daemon_socket()).unwrap();
    let streams: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
    let kept = Arc::clone(&streams);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            kept.lock().unwrap().push(stream.try_clone().unwrap());
            std::thread::spawn(move || {
                let mut writer = stream.try_clone().unwrap();
                for line in std::io::BufReader::new(stream)
                    .lines()
                    .map_while(Result::ok)
                {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": null });
                    if writeln!(writer, "{reply}").is_err() {
                        break;
                    }
                }
            });
        }
    });
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    let call = json!({ "path": fx.project.display().to_string(), "method": "daemon.ping", "params": null });
    invoke(&webview, "rpc", call.clone()).unwrap();

    for stream in streams.lock().unwrap().iter() {
        let _ = stream.shutdown(Shutdown::Both);
    }
    eventually("the closed connection refuses a call", || {
        invoke(&webview, "rpc", call.clone()).is_err_and(|error| error["code"] == code::NOT_SENT)
    });

    assert_eq!(exited.recv_timeout(WAIT).unwrap()["recovery"], "waiting");
    eventually("the Project reopens", || {
        fx.file("starts").lines().count() == 2
    });
}

fn restored(
    fx: &Fixture,
    paths: &[&Path],
) -> (
    App<MockRuntime>,
    Arc<AppState>,
    Arc<std::sync::Mutex<Vec<String>>>,
) {
    let open: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let saved = json!({ "open": open, "recent": [], "names": {} });
    std::fs::create_dir_all(fx.dir.path().join("data")).unwrap();
    std::fs::write(fx.dir.path().join("data/projects.json"), saved.to_string()).unwrap();
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let state = Arc::new(AppState::new(fx.config.clone()));
    let refusals = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (handle, restoring, reported) = (
        app.handle().clone(),
        Arc::clone(&state),
        Arc::clone(&refusals),
    );
    tauri::async_runtime::spawn(async move {
        restoring
            .restore(&handle, |message| reported.lock().unwrap().push(message))
            .await
    });
    (app, state, refusals)
}

fn ping(state: &AppState, project: &Path) -> Result<Value, rpc::RpcError> {
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(
            WAIT,
            state.rpc(&project.display().to_string(), "daemon.ping", Value::Null),
        )
        .await
        .expect("the call settles")
    })
}

#[test]
fn s6505b_a_restored_project_still_starting_is_listed_running_and_its_calls_wait() {
    let fx = Fixture::new(concat!(
        "if [ \"$(basename \"$1\")\" = my-project ]; then read go < '{dir}/go'; fi\n",
        "ln -s \"{dir}/real-$(basename \"$1\").sock\" \"$RUPD_SOCKET\"\n",
        bound!(),
        "\nexec cat"
    ));
    let second = fx.second_project("second-project");
    fx.serve_real_daemon_named("my-project");
    fx.serve_real_daemon_named("second-project");
    let (_app, state, _) = restored(&fx, &[&fx.project, &second]);
    eventually("the restore to list both Projects", || {
        state.projects().unwrap().len() == 2
    });

    let listed = state.projects().unwrap();
    let calling = {
        let state = Arc::clone(&state);
        let second = second.clone();
        std::thread::spawn(move || ping(&state, &second))
    };
    std::thread::sleep(Duration::from_millis(100));
    fx.release();

    assert!(
        listed.iter().all(|project| project.running),
        "a Project whose Daemon is starting is not an exited one: {listed:?}"
    );
    let pong = calling
        .join()
        .unwrap()
        .expect("a call made while the Daemon starts waits for it");
    assert_eq!(pong["pong"], true);
}

#[test]
fn s6505b_a_restored_project_whose_first_start_fails_stays_listed_running_and_connects() {
    let fx = Fixture::new(concat!(
        "name=\"$(basename \"$1\")\"\n",
        "echo x >> \"{dir}/starts-$name\"\n",
        "if [ \"$name\" = second-project ] && [ \"$(wc -l < \"{dir}/starts-$name\")\" -eq 1 ]; then\n",
        "  echo 'project.db: unable to open database file' >&2; exit 3\n",
        "fi\n",
        "ln -s \"{dir}/real-$name.sock\" \"$RUPD_SOCKET\"\n",
        bound!(),
        "\nexec cat"
    ));
    let second = fx.second_project("second-project");
    fx.serve_real_daemon_named("my-project");
    fx.serve_real_daemon_named("second-project");
    let (_app, state, refusals) = restored(&fx, &[&fx.project, &second]);
    eventually("the second Project's first start to fail", || {
        refusals.lock().unwrap().len() == 1
    });

    let listed_exited = {
        let (state, second) = (Arc::clone(&state), second.display().to_string());
        let fx_starts = fx.dir.path().join("starts-second-project");
        std::thread::spawn(move || {
            let mut exited = Vec::new();
            while std::fs::read_to_string(&fx_starts)
                .unwrap_or_default()
                .lines()
                .count()
                < 2
            {
                exited.extend(
                    state
                        .projects()
                        .unwrap()
                        .into_iter()
                        .filter(|project| project.path == second && !project.running),
                );
                std::thread::yield_now();
            }
            exited
        })
    };
    let pong = ping(&state, &second).expect("a call made during the backoff waits for the retry");

    assert_eq!(pong["pong"], true);
    assert_eq!(listed_exited.join().unwrap(), []);
    assert_eq!(fx.file("starts-second-project").lines().count(), 2);
    assert_eq!(fx.file("starts-my-project").lines().count(), 1);
    assert!(refusals.lock().unwrap()[0].contains("unable to open database file"));
}

const DOWN_THEN: &str = "echo x >> '{dir}/starts'\n\
     n=$(wc -l < '{dir}/starts')\n\
     if [ \"$n\" -gt 1 ] && [ \"$n\" -lt FIRST_UP ]; then echo 'boom' >&2; exit 3; fi\n\
     {link}\n\
     if [ \"$n\" -eq 1 ] || [ \"$n\" -eq FIRST_UP ]; then read go < '{dir}/go'; exit 0; fi\n\
     if [ \"$n\" -gt FIRST_UP ]; then LATER; fi\n\
     exit 0";

fn down_then(first_up: u8, later: &str) -> String {
    DOWN_THEN
        .replace("FIRST_UP", &first_up.to_string())
        .replace("LATER", later)
}

fn start_times(fx: &Fixture, from: Instant, count: usize) -> Vec<Duration> {
    let times = std::cell::RefCell::new(Vec::new());
    eventually("the starts", || {
        if fx.file("starts").lines().count() > times.borrow().len() {
            times.borrow_mut().push(from.elapsed());
        }
        times.borrow().len() >= count
    });
    times.into_inner()
}

fn waits_between(times: &[Duration]) -> Vec<Duration> {
    times.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

fn at_least(wait: Duration, gap: Duration) -> bool {
    gap + Duration::from_millis(15) >= wait
}

#[test]
fn rd13383a_a_daemon_that_stays_down_is_started_again_every_60_seconds() {
    let mut fx = Fixture::new(&down_then(200, "exec cat"));
    let waits = [
        Duration::from_millis(50),
        Duration::from_millis(150),
        Duration::from_millis(450),
    ];
    let steady = Duration::from_millis(700);
    fx.config.reopen_waits = waits;
    fx.config.reopen_steady = steady;
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    let released = Instant::now();
    fx.release();

    let times = start_times(&fx, released, 6);
    let gaps = waits_between(&times);
    let expected = [waits[1], waits[2], steady, steady];
    assert!(at_least(waits[0], times[1]));
    for (gap, wait) in gaps[1..].iter().zip(expected) {
        assert!(at_least(wait, *gap), "{gap:?} is shorter than {wait:?}");
        assert!(
            *gap < wait + Duration::from_millis(400),
            "{gap:?} is not one wait of {wait:?}"
        );
    }
    let events: Vec<Value> = exited.try_iter().collect();
    let waiting = events.iter().filter(|e| e["recovery"] == "waiting").count();
    let disconnected = events.iter().filter(|e| e["recovery"].is_null()).count();
    assert_eq!((waiting, disconnected), (3, 1));

    invoke(
        &webview,
        "close_project",
        json!({ "path": fx.project.display().to_string() }),
    )
    .unwrap();
    let starts = fx.file("starts").lines().count();
    std::thread::sleep(steady * 2);
    assert_eq!(fx.file("starts").lines().count(), starts);
}

#[test]
fn rd13383b_a_late_reopen_restores_the_project_and_resets_the_waits() {
    let mut fx = Fixture::new(&down_then(6, "exec cat"));
    let first = Duration::from_millis(60);
    let steady = Duration::from_millis(1200);
    fx.config.reopen_waits = [
        first,
        Duration::from_millis(300),
        Duration::from_millis(300),
    ];
    fx.config.reopen_steady = steady;
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    eventually("the late start", || fx.file("starts").lines().count() == 6);

    let before: Vec<Value> = exited.try_iter().collect();
    assert_eq!(before.iter().filter(|e| e["recovery"].is_null()).count(), 1);
    let (channel, _refetched) = event_channel();
    eventually("the Project reconnects", || {
        tauri::async_runtime::block_on(app.state::<AppState>().subscribe(
            &fx.project.display().to_string(),
            channel.clone(),
            None,
        ))
        .is_ok()
    });
    std::thread::sleep(Duration::from_millis(200));
    let after: Vec<Value> = exited.try_iter().collect();
    assert!(
        after.iter().all(|e| e["recovery"] == "connecting"),
        "{after:?}"
    );
    assert_eq!(fx.file("starts").lines().count(), 6);

    let exit = Instant::now();
    fx.release();
    let event = std::iter::from_fn(|| exited.recv_timeout(WAIT).ok())
        .find(|e| e["recovery"] != "connecting")
        .unwrap();
    assert_eq!(event["recovery"], "waiting");
    eventually("the seventh start", || {
        fx.file("starts").lines().count() == 7
    });
    let gap = exit.elapsed();
    assert!(at_least(first, gap), "{gap:?} is shorter than {first:?}");
    assert!(
        gap < Duration::from_millis(280),
        "{gap:?} is not the first wait"
    );
    assert_eq!(fx.file("starts").lines().count(), 7);
}

#[test]
fn rd13383c_close_cancels_the_pending_try_and_reopen_starts_at_once() {
    let mut fx = Fixture::new(&down_then(5, "echo boom >&2; exit 3"));
    let steady = Duration::from_millis(1500);
    fx.config.reopen_waits = [Duration::from_millis(20); 3];
    fx.config.reopen_steady = steady;
    fx.serve_real_daemon();
    let (app, webview) = app(fx.config.clone(), None);
    let exited = daemon_exited(&app);
    open(&webview, &fx.project);
    fx.release();
    eventually("the Project is down", || {
        fx.file("starts").lines().count() == 4
    });
    eventually("Disconnected shows", || {
        exited.try_iter().any(|e| e["recovery"].is_null())
    });

    let reopened = Instant::now();
    open(&webview, &fx.project);
    assert!(reopened.elapsed() < steady / 2);
    eventually("the start at once", || {
        fx.file("starts").lines().count() == 5
    });

    fx.release();
    assert_eq!(exited.recv_timeout(WAIT).unwrap()["recovery"], "waiting");
    let exit = Instant::now();
    eventually("the count starts over", || {
        fx.file("starts").lines().count() == 6
    });
    assert!(exit.elapsed() < steady / 2);
    eventually("the Project is down again", || {
        fx.file("starts").lines().count() == 8
    });

    invoke(
        &webview,
        "close_project",
        json!({ "path": fx.project.display().to_string() }),
    )
    .unwrap();
    std::thread::sleep(steady * 3 / 2);
    assert_eq!(fx.file("starts").lines().count(), 8);

    let mut lingering = Fixture::new("echo $$ >> '{dir}/pids'\n{link}\nexec sleep 60");
    lingering.config.close_bound = Duration::from_secs(2);
    lingering.config.reopen_waits = [Duration::from_secs(60); 3];
    let hangup = std::os::unix::net::UnixListener::bind(lingering.real_daemon_socket()).unwrap();
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        let (stream, _) = hangup.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        for line in BufReader::new(stream).lines().take(2) {
            let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
            writeln!(writer, "{}", json!({"id": request["id"], "result": null})).unwrap();
        }
    });
    let state = Arc::new(AppState::new(lingering.config.clone()));
    let bare = mock_builder().build(mock_context(noop_assets())).unwrap();
    let told = daemon_exited(&bare);
    tauri::async_runtime::block_on(state.open_project(bare.handle(), &lingering.project)).unwrap();
    let path = lingering.project.display().to_string();
    eventually("the hangup is seen", || {
        tauri::async_runtime::block_on(state.rpc(&path, "daemon.ping", Value::Null)).is_err()
    });
    assert_eq!(told.recv_timeout(WAIT).unwrap()["recovery"], "waiting");
    let last: u32 = lingering
        .file("pids")
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        super::update_exit::kill_zero(last),
        "no Daemon left alive while the try is pending"
    );

    state.close();

    assert!(
        !super::update_exit::kill_zero(last),
        "the Daemon outlived close()"
    );
    assert_eq!(lingering.file("pids").lines().count(), 1);
}
