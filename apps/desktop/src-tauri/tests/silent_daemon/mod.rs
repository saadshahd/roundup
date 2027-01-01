use super::update_exit::{kill_zero, serve_one_answer};
use super::*;

fn bare(fx: &Fixture) -> (App<MockRuntime>, Arc<AppState>) {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    (app, Arc::new(AppState::new(fx.config.clone())))
}

fn open_bare(
    app: &App<MockRuntime>,
    state: &AppState,
    project: &Path,
) -> Result<desktop::Project, rpc::RpcError> {
    tauri::async_runtime::block_on(state.open_project(app.handle(), project))
}

fn pids(fx: &Fixture) -> Vec<u32> {
    fx.file("pids")
        .lines()
        .map(|pid| pid.parse().unwrap())
        .collect()
}

#[test]
fn rl11661b_a_daemon_that_stops_answering_is_ended_and_its_project_reopens() {
    let mut fx = Fixture::new("echo $$ >> '{dir}/pids'\n{link}\nexec cat");
    fx.config.ping_bound = Duration::from_millis(100);
    fx.config.reopen_waits = [Duration::from_millis(50); 3];
    serve_one_answer(fx.real_daemon_socket());
    let (app, state) = bare(&fx);
    let exited = daemon_exited(&app);

    open_bare(&app, &state, &fx.project).unwrap();

    let told = exited.recv_timeout(WAIT).unwrap();
    assert_eq!(told["reason"], "not-responding");
    assert_eq!(told["recovery"], "waiting");
    assert!(!kill_zero(pids(&fx)[0]), "the silent Daemon still runs");
    eventually("the Project reopens", || pids(&fx).len() == 2);
}

#[test]
fn rl11661c_a_daemon_that_ignores_its_closed_stdin_is_gone_after_close() {
    let mut fx = Fixture::new("echo $$ >> '{dir}/pids'\n{link}\nexec sleep 60");
    fx.config.close_bound = Duration::from_millis(300);
    fx.serve_real_daemon();
    let (app, state) = bare(&fx);
    open_bare(&app, &state, &fx.project).unwrap();

    state.close();

    assert!(!kill_zero(pids(&fx)[0]), "the Daemon outlived the App");
}

#[test]
fn rl11661e_a_silent_lock_holder_is_offered_and_the_project_opens_only_once_it_is_gone() {
    let mut fx = Fixture::new(
        "if kill -0 $(cat '{dir}/holder') 2>/dev/null; then echo 'rupd: refusing to start' >&2; exit 1; fi\n{link}\nexec cat",
    );
    fx.config.ping_bound = Duration::from_millis(300);
    fx.serve_real_daemon();
    let data = fx.dir.path().join("data");
    fx.config.data_dir = Some(data.clone());
    let silent = fx.dir.path().join("silent.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&silent).unwrap();
    let mut held = Command::new("sleep").arg("60").spawn().unwrap();
    let pid = held.id();
    std::thread::spawn(move || held.wait());
    std::fs::write(fx.dir.path().join("holder"), pid.to_string()).unwrap();
    let holder = rupd::data::LockHolder::of(pid, &silent).unwrap();
    let lock = rupd::data::project_data(&data, &fx.project)
        .unwrap()
        .join("rupd.lock");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    std::fs::write(lock, serde_json::to_vec(&holder).unwrap()).unwrap();
    let (app, state) = bare(&fx);
    let exited = daemon_exited(&app);

    let refused = open_bare(&app, &state, &fx.project).unwrap_err();

    assert_eq!(refused.code, code::DAEMON_STUCK);
    assert_eq!(exited.recv_timeout(WAIT).unwrap()["reason"], "stuck");
    assert!(!state.projects().unwrap()[0].running);
    assert!(holder.running(), "the holder ended without the user's word");

    tauri::async_runtime::block_on(state.stop_stuck_daemon(&fx.project)).unwrap();

    assert!(!holder.running());
    open_bare(&app, &state, &fx.project).unwrap();
}

#[test]
fn rd13383d_a_daemon_ended_for_silence_is_started_again_every_60_seconds() {
    let mut fx = Fixture::new(
        "echo $$ >> '{dir}/pids'\n\
         if [ \"$(wc -l < '{dir}/pids')\" -gt 1 ]; then exit 3; fi\n\
         {link}\nexec cat",
    );
    fx.config.ping_bound = Duration::from_millis(100);
    fx.config.reopen_waits = [Duration::from_millis(50); 3];
    fx.config.reopen_steady = Duration::from_millis(150);
    serve_one_answer(fx.real_daemon_socket());
    let (app, state) = bare(&fx);
    let exited = daemon_exited(&app);

    open_bare(&app, &state, &fx.project).unwrap();

    assert_eq!(
        exited.recv_timeout(WAIT).unwrap()["reason"],
        "not-responding"
    );
    eventually("the Daemon is started every steady wait", || {
        pids(&fx).len() >= 7
    });
    let lines: Vec<_> = exited.try_iter().collect();
    let given_up = lines
        .iter()
        .filter(|told| told["recovery"].is_null())
        .count();
    assert!(given_up <= 1, "a try added a line: {lines:?}");
}
