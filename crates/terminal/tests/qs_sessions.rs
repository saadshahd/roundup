#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use contracts::terminal::SpawnParams;
use rpc::Bus;
use serde_json::{Value, json};
use terminal::Terminals;
use terminal::reconcile::{Step, labels};

const OLD: Duration = Duration::from_secs(120);
const SOON: Duration = Duration::from_millis(500);

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        std::fs::write(dir.path().join("herdr-core-persist"), "").unwrap();
        std::os::unix::fs::symlink(
            env!("CARGO_BIN_EXE_herdr-core-test"),
            dir.path().join("core"),
        )
        .unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn daemon(&self) -> Terminals {
        Terminals::open(self.path(), Bus::new())
            .unwrap()
            .with_core(self.path().join("core"))
    }

    fn break_core(&self) {
        let core = self.path().join("core");
        std::fs::remove_file(&core).unwrap();
        std::os::unix::fs::symlink("/bin/false", core).unwrap();
    }

    fn states(&self) -> PathBuf {
        self.path().join(".local/state/herdr-core")
    }

    fn sessions(&self) -> BTreeSet<String> {
        let Ok(states) = std::fs::read_dir(self.states()) else {
            return BTreeSet::new();
        };
        states
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.contains("-test-"))
            .collect()
    }

    fn params(&self, command: &[&str]) -> SpawnParams {
        SpawnParams {
            cwd: self.path().to_string_lossy().into_owned(),
            command: Some(command.iter().map(|part| (*part).to_owned()).collect()),
            env: BTreeMap::new(),
            unset: Vec::new(),
            cols: 80,
            rows: 24,
            machine: None,
        }
    }

    fn age(&self, session: &str) {
        let state = std::fs::File::open(self.states().join(session)).unwrap();
        state.set_modified(SystemTime::now() - OLD).unwrap();
    }

    fn silence(&self, session: &str) -> PathBuf {
        let marker = self.path().join(format!("herdr-core-silent-{session}"));
        std::fs::write(&marker, "").unwrap();
        marker
    }

    async fn direct(&self, session: Option<&str>) -> herdr::Conn {
        let mut command = tokio::process::Command::new(self.path().join("core"));
        command
            .arg("connect")
            .env("TMPDIR", self.path())
            .env("HOME", self.path());
        if let Some(session) = session {
            command.args(["--session", session]);
        }
        herdr::Conn::spawn(command, Duration::from_secs(15))
            .await
            .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.path().join("herdr-core-persist"));
    }
}

async fn run_directly(conn: &herdr::Conn, command: &str, labels: Value) -> (String, u32) {
    let ran = conn
        .call(
            "terminal.run",
            json!({"argv":[command],"cwd":"/tmp","env":{},"size":{"cols":80,"rows":24},"labels":labels}),
        )
        .await
        .unwrap();
    (
        ran["address"].as_str().unwrap().to_owned(),
        u32::try_from(ran["pid"].as_u64().unwrap()).unwrap(),
    )
}

async fn run_finished(conn: &herdr::Conn, labels: Value) -> String {
    let (id, _) = run_directly(conn, "pwd", labels).await;
    let ended = async {
        while conn
            .call("terminal.get", json!({"terminal": id}))
            .await
            .unwrap()["state"]
            != "finished"
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), ended)
        .await
        .unwrap();
    id
}

fn address(terminals: &Terminals, id: &str) -> String {
    terminals.core_record(id).unwrap().unwrap().0
}

fn session(terminals: &Terminals, id: &str) -> String {
    let address = address(terminals, id);
    address.split_once('/').unwrap().0.to_owned()
}

async fn pids(terminals: &Terminals) -> BTreeSet<u32> {
    let listed = terminals.list().await.into_iter();
    listed.filter_map(|t| t.program_pid).collect()
}

async fn echoes(terminals: &Terminals, id: &str, text: &str) {
    let mut output = terminals.subscribe_output(id).unwrap();
    terminals
        .write(id, format!("{text}\n").as_bytes())
        .await
        .unwrap();
    let shown = async {
        while !terminals
            .read_screen(id, None)
            .unwrap()
            .lines
            .iter()
            .any(|line| line.contains(text))
        {
            output.next().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), shown)
        .await
        .unwrap_or_else(|_| panic!("{id} never shows {text}"));
}

#[tokio::test]
async fn qs1_two_terminals_run_in_two_sessions() {
    let home = Home::new();
    let terminals = home.daemon();
    let one = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let two = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let named = BTreeSet::from([session(&terminals, &one.id), session(&terminals, &two.id)]);
    assert_eq!(named.len(), 2);
    assert_eq!(home.sessions(), named);
    let shared = std::fs::read_dir(home.states()).unwrap().count() - named.len();
    assert_eq!(shared, 0, "the shared session was started");
    echoes(&terminals, &one.id, "first").await;
    echoes(&terminals, &two.id, "second").await;
}

#[tokio::test]
async fn qs1_an_agent_started_twice_keeps_its_one_session() {
    let home = Home::new();
    let (first, second) = (home.daemon(), home.daemon());
    let start = |terminals| {
        let terminals: &Terminals = terminals;
        terminals.spawn_labelled(home.params(&["cat"]), labels("p", "a", "1", None, None))
    };
    let one = start(&first).await.unwrap();
    let again = start(&second).await.unwrap();
    assert_eq!(address(&first, &one.id), address(&second, &again.id));
    assert_eq!(pids(&first).await, pids(&second).await);
    assert_eq!(home.sessions().len(), 1);
    let shared = home.direct(None).await;
    let old = run_directly(&shared, "cat", labels("p", "old", "1", None, None)).await;
    let kept = first
        .spawn_labelled(home.params(&["cat"]), labels("p", "old", "1", None, None))
        .await
        .unwrap();
    assert_eq!(address(&first, &kept.id), old.0);
    assert_eq!(home.sessions().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn qs2_ending_a_terminal_that_just_exited_says_it_is_gone() {
    let home = Home::new();
    let terminals = std::sync::Arc::new(home.daemon());
    let mut kills = tokio::task::JoinSet::new();
    for after in 0..40 {
        let spawned = terminals
            .spawn(home.params(&["sleep", "0.2"]))
            .await
            .unwrap();
        let terminals = std::sync::Arc::clone(&terminals);
        kills.spawn(async move {
            tokio::time::sleep(Duration::from_millis(180 + after)).await;
            terminals.kill(&spawned.id).await
        });
    }

    let refused: Vec<_> = kills
        .join_all()
        .await
        .into_iter()
        .filter_map(Result::err)
        .filter(|err| err.code != rpc::code::NOT_FOUND)
        .collect();

    assert!(refused.is_empty(), "{refused:?}");
}

#[tokio::test]
async fn qs2_an_exit_leaves_no_session() {
    let home = Home::new();
    let terminals = home.daemon();
    let ended = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let left = terminals
        .spawn(home.params(&["sh", "-c", "read line; exit 3"]))
        .await
        .unwrap();
    assert_eq!(home.sessions().len(), 2);
    terminals.kill(&ended.id).await.unwrap();
    assert_eq!(home.sessions().len(), 1);
    terminals.write(&left.id, b"\n").await.unwrap();
    terminals.wait_program_ended(&left.id).await;
    assert_eq!(home.sessions(), BTreeSet::new());
}

#[tokio::test]
async fn qs2_a_failed_start_leaves_no_session() {
    let home = Home::new();
    let terminals = home.daemon();
    std::fs::write(home.path().join("herdr-core-refuse-saves"), "").unwrap();
    assert!(terminals.spawn(home.params(&["cat"])).await.is_err());
    assert!(home.states().exists(), "no session was made");
    assert_eq!(home.sessions(), BTreeSet::new());
}

#[tokio::test]
async fn qs3_a_session_without_a_program_is_cleared_and_the_rest_stay() {
    let home = Home::new();
    let terminals = home.daemon();
    let started = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let live = session(&terminals, &started.id);
    let mine = &live[..4];
    let (made, over, young) = (
        format!("{mine}aaa"),
        format!("{mine}bbb"),
        format!("{mine}ccc"),
    );
    for name in [&made, &over, &young, "foreign"] {
        drop(home.direct(Some(name)).await);
    }
    let conn = home.direct(Some(&over)).await;
    run_finished(&conn, json!({})).await;
    for name in [&made, &over, &live, "foreign"] {
        home.age(name);
    }
    home.daemon().clear_unused_sessions().await;
    assert_eq!(
        home.sessions(),
        BTreeSet::from([live, young, "foreign".to_owned()])
    );
    assert!(conn.is_closed(), "the finished session's core goes on");
    echoes(&terminals, &started.id, "still here").await;
}

#[tokio::test]
async fn qs4_a_terminal_of_the_shared_session_goes_on_beside_new_ones() {
    let home = Home::new();
    let shared = home.direct(None).await;
    let (old, pid) = run_directly(&shared, "cat", labels("p", "a", "1", None, None)).await;
    let terminals = home.daemon();
    let (_, live) = terminals
        .reconcile_open("p", &["a".to_owned()])
        .await
        .unwrap();
    assert_eq!(live.iter().map(|t| &t.address).collect::<Vec<_>>(), [&old]);
    let adopted = terminal::Adopted {
        cwd: home.path().to_string_lossy().into_owned(),
        cols: 80,
        rows: 24,
        program: "cat".to_owned(),
        machine: None,
        draft: terminal::Draft::Clear,
    };
    let again = terminals.reattach(&old, adopted, None).await.unwrap();
    assert_eq!(address(&terminals, &again.id), old);
    assert_eq!(pids(&terminals).await, BTreeSet::from([pid]));
    let new = terminals.spawn(home.params(&["cat"])).await.unwrap();
    assert_eq!(
        home.sessions(),
        BTreeSet::from([session(&terminals, &new.id)])
    );
    terminals.restart_core().await.unwrap();
    echoes(&terminals, &again.id, "after").await;
    terminals.kill(&again.id).await.unwrap();
    assert_eq!(home.sessions().len(), 1);
}

#[tokio::test]
async fn qs8_a_new_daemon_reaches_a_running_session_without_starting_its_core() {
    let home = Home::new();
    let before = home.daemon();
    let started = before
        .spawn_labelled(home.params(&["cat"]), labels("p", "a", "1", None, None))
        .await
        .unwrap();
    home.break_core();
    let after = home.daemon();
    let (_, live) = after.reconcile_open("p", &["a".to_owned()]).await.unwrap();
    assert_eq!(
        live.into_iter().map(|t| t.address).collect::<Vec<_>>(),
        [address(&before, &started.id)]
    );
}

#[tokio::test]
async fn qs5_a_new_daemon_lists_every_session() {
    let home = Home::new();
    let before = home.daemon();
    for agent in ["a", "gone"] {
        before
            .spawn_labelled(home.params(&["cat"]), labels("p", agent, "1", None, None))
            .await
            .unwrap();
    }
    let running = address(&before, "1");
    let over = address(&before, "2");
    let ended = format!("{}aaa", &running[..4]);
    let conn = home.direct(Some(&ended)).await;
    let own = run_finished(&conn, labels("p", "a", "1", None, None)).await;
    let conn = home.direct(None).await;
    let shared = run_finished(&conn, labels("p", "a", "1", None, None)).await;
    std::fs::write(home.states().join("rubbish"), "").unwrap();
    let after = home.daemon();
    let (done, live) = after.reconcile_open("p", &["a".to_owned()]).await.unwrap();
    assert_eq!(
        done,
        [
            Step::Remove(shared),
            Step::Remove(format!("{ended}/{own}")),
            Step::End(over)
        ]
    );
    let shown = after.list().await;
    assert_eq!(shown.len(), 2, "{shown:?}");
    for terminal in &shown {
        assert_eq!((terminal.running, terminal.exit_code), (false, Some(0)));
        let left = after.read_screen(&terminal.id, None).unwrap().lines;
        assert_eq!(left.first().map(String::as_str), Some("/tmp"));
    }
    assert_eq!(
        live.iter().map(|t| &t.address).collect::<Vec<_>>(),
        [&running]
    );
    std::fs::remove_file(home.states().join("rubbish")).unwrap();
    assert_eq!(home.sessions().len(), 1);
    let (_, adopted) = before.core_record("1").unwrap().unwrap();
    let again = after.reattach(&running, adopted, None).await.unwrap();
    echoes(&after, &again.id, "found").await;
}

async fn past_the_wait<T>(others_answer_in: Duration, work: impl Future<Output = T>) -> T {
    let mut work = std::pin::pin!(work);
    loop {
        if let Ok(done) = tokio::time::timeout(others_answer_in, &mut work).await {
            return done;
        }
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(16)).await;
        tokio::time::resume();
    }
}

#[tokio::test]
async fn qs5_a_silent_session_that_could_hold_the_agent_stops_its_start() {
    let home = Home::new();
    let before = home.daemon();
    let start = |terminals| {
        let terminals: &Terminals = terminals;
        terminals.spawn_labelled(home.params(&["cat"]), labels("p", "a", "1", None, None))
    };
    let one = start(&before).await.unwrap();
    let silent = home.silence(&session(&before, &one.id));
    let after = home.daemon();
    for daemon in [&before, &after] {
        let refused = past_the_wait(SOON, start(daemon))
            .await
            .map(|spawned| spawned.id);
        assert!(refused.unwrap_err().message.contains("core_silent"));
        assert_eq!(home.sessions().len(), 1, "a second program was started");
    }
    let looked = past_the_wait(SOON, after.live_program(None, "p", "a")).await;
    assert!(looked.unwrap_err().message.contains("core_silent"));
    std::fs::remove_file(silent).unwrap();
    let again = start(&after).await.unwrap();
    assert_eq!(address(&after, &again.id), address(&before, &one.id));
}

#[tokio::test]
async fn qs5_a_silent_session_of_another_terminal_delays_no_start() {
    let home = Home::new();
    let before = home.daemon();
    let other = before
        .spawn_labelled(home.params(&["cat"]), labels("p", "other", "1", None, None))
        .await
        .unwrap();
    let held = address(&before, &other.id);
    let after = home.daemon();
    after.remember_program(&held, "p", "other");
    home.silence(&session(&before, &other.id));
    for (daemon, agent) in [(&before, "a"), (&after, "b")] {
        let started =
            daemon.spawn_labelled(home.params(&["cat"]), labels("p", agent, "1", None, None));
        tokio::time::timeout(Duration::from_secs(5), started)
            .await
            .expect("the start waits for a session of another Agent")
            .unwrap();
    }
}

#[tokio::test]
async fn qs5_a_silent_session_hides_only_its_own_terminal() {
    let home = Home::new();
    let before = home.daemon();
    for agent in ["a", "b"] {
        before
            .spawn_labelled(home.params(&["cat"]), labels("p", agent, "1", None, None))
            .await
            .unwrap();
    }
    home.silence(&session(&before, "1"));
    let after = home.daemon();
    let agents = ["a".to_owned(), "b".to_owned()];
    let (done, live) = past_the_wait(4 * SOON, after.reconcile_open("p", &agents))
        .await
        .unwrap();
    assert!(done.is_empty(), "{done:?}");
    assert_eq!(
        live.iter().map(|t| &t.address).collect::<Vec<_>>(),
        [&address(&before, "2")]
    );
}

#[tokio::test]
async fn qs6_restart_core_restarts_every_session() {
    let home = Home::new();
    let terminals = home.daemon();
    let one = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let two = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let (before, sessions) = (pids(&terminals).await, home.sessions());
    terminals.restart_core().await.unwrap();
    echoes(&terminals, &one.id, "one").await;
    echoes(&terminals, &two.id, "two").await;
    assert_eq!(pids(&terminals).await, before);
    assert_eq!(home.sessions(), sessions);
}

#[tokio::test]
async fn qs7_names_tell_the_two_apps_apart() {
    let home = Home::new();
    let app = home.daemon();
    let dev = home.daemon().with_session("roundup-dev");
    let mine = app.spawn(home.params(&["cat"])).await.unwrap();
    let theirs = dev
        .spawn_labelled(home.params(&["cat"]), labels("p", "a", "1", None, None))
        .await
        .unwrap();
    for name in home.sessions() {
        assert_eq!(name.len(), "roundup".len(), "{name}");
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        );
        home.age(&name);
    }
    let name = session(&app, &mine.id);
    assert_ne!(name[..4], session(&dev, &theirs.id)[..4]);
    let (done, live) = app.reconcile_open("p", &[]).await.unwrap();
    assert_eq!((done.len(), live.len()), (0, 0));
    app.kill(&mine.id).await.unwrap();
    echoes(&dev, &theirs.id, "apart").await;
}

#[tokio::test]
async fn qs7_one_configured_socket_keeps_the_shared_session() {
    let home = Home::new();
    let config = home.path().join(".config/herdr-core");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("config.toml"),
        "# a comment\nsocket = \"/tmp/x.sock\"\n",
    )
    .unwrap();
    let terminals = home.daemon();
    let one = terminals.spawn(home.params(&["cat"])).await.unwrap();
    let two = terminals.spawn(home.params(&["cat"])).await.unwrap();
    terminals.kill(&one.id).await.unwrap();
    echoes(&terminals, &two.id, "still").await;
    assert_eq!(home.sessions(), BTreeSet::new());
    home.break_core();
    let asked = home.daemon().reconcile_open("p", &[]).await;
    assert!(
        asked.is_err(),
        "the configured socket is the core's to find"
    );
}
