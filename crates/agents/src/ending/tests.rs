use std::sync::Arc;

use contracts::EventData;
use contracts::terminal::{ExitedEvent, SpawnParams, TitleEvent};
use rpc::Bus;

use terminal::Terminals;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::TryRecvError;

use tokio::time::Instant;

use crate::agent::Runs;
use crate::tests::*;
#[tokio::test]
async fn wait_for_exit_keeps_waiting_past_a_lag() {
    let (tx, mut rx) = broadcast::channel(1);
    tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
        id: "1".into(),
        title: "a".into(),
    })))
    .unwrap();
    tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
        id: "1".into(),
        title: "b".into(),
    })))
    .unwrap();
    tx.send(Arc::new(EventData::TerminalExited(ExitedEvent {
        id: "1".into(),
        code: Some(0),
    })))
    .unwrap();

    crate::ending::wait_for_exit(&mut rx).await;
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}
#[tokio::test]
async fn wait_for_exit_keeps_waiting_past_an_ordinary_event() {
    let (tx, mut rx) = broadcast::channel(8);
    tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
        id: "1".into(),
        title: "a".into(),
    })))
    .unwrap();
    tx.send(Arc::new(EventData::TerminalExited(ExitedEvent {
        id: "1".into(),
        code: Some(0),
    })))
    .unwrap();

    crate::ending::wait_for_exit(&mut rx).await;
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}
#[tokio::test]
async fn kill_or_already_gone_returns_a_failed_kills_error_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = spawn_raw(&terminals, dir.path(), "sleep 30").await;
    tokio::time::pause();
    let began = Instant::now();

    let err = crate::ending::kill_or_already_gone(&FailingKill, &terminals, &spawned.id)
        .await
        .unwrap_err();

    assert_eq!(err.code, rpc::code::INTERNAL);
    assert!(began.elapsed() < crate::CLEAN_EXIT_BOUND + crate::KILL_WAIT_BOUND / 2);
}
struct LeavesRunning(rpc::RpcError);

#[async_trait::async_trait]
impl crate::KillsTerminals for LeavesRunning {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        Err(rpc::RpcError::new(self.0.code, self.0.message.clone()))
    }
}

struct Ignored;

#[async_trait::async_trait]
impl crate::KillsTerminals for Ignored {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        Ok(())
    }
}

#[tokio::test]
async fn rsr1b_a_stop_that_times_out_leaves_the_removal_unfinished_until_the_program_ends() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = spawn_raw(&terminals, dir.path(), "exec sleep 30").await;

    tokio::time::pause();
    let err = crate::ending::stop_until_gone(&Ignored, &terminals, &spawned.id)
        .await
        .unwrap_err();
    tokio::time::resume();

    assert_eq!(err.code, rpc::code::UNKNOWN_OUTCOME);
    terminals.kill(&spawned.id).await.unwrap();
}

#[tokio::test]
async fn rsr1b_a_kill_answering_not_found_for_a_live_program_is_not_an_exit() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = spawn_raw(&terminals, dir.path(), "exec sleep 30").await;
    let lost = LeavesRunning(rpc::RpcError::not_found("Terminal"));

    tokio::time::pause();
    let err = crate::ending::stop_until_gone(&lost, &terminals, &spawned.id)
        .await
        .unwrap_err();
    tokio::time::resume();

    assert_eq!(err.code, rpc::code::UNKNOWN_OUTCOME);
    terminals.kill(&spawned.id).await.unwrap();
}

async fn real_pause(millis: u64) {
    crate::lane::unlaned()
        .blocking(move || std::thread::sleep(std::time::Duration::from_millis(millis)))
        .await;
}
struct RecordedKill(std::path::PathBuf, std::sync::Mutex<Vec<Vec<u8>>>);

#[async_trait::async_trait]
impl crate::KillsTerminals for RecordedKill {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        for _ in 0..100 {
            let seen = std::fs::read(&self.0).unwrap_or_default();
            if seen.len() >= crate::claude_code::EXIT_PRESSES {
                break;
            }
            real_pause(20).await;
            tokio::task::yield_now().await;
        }
        self.1
            .lock()
            .unwrap()
            .push(std::fs::read(&self.0).unwrap_or_default());
        Ok(())
    }
}
async fn spawn_raw(
    terminals: &Terminals,
    dir: &std::path::Path,
    script: &str,
) -> terminal::Spawned {
    let ready = dir.join("ready");
    let spawned = terminals
        .spawn(SpawnParams {
            cwd: dir.to_string_lossy().into_owned(),
            command: Some(vec![
                "sh".into(),
                "-c".into(),
                format!("stty raw -echo; touch {}; {script}", ready.display()),
            ]),
            env: Default::default(),
            unset: Vec::new(),
            cols: 80,
            rows: 24,
            machine: None,
        })
        .await
        .unwrap();
    while !ready.exists() {
        real_pause(10).await;
    }
    spawned
}
#[tokio::test]
async fn a7_stop_types_claude_codes_exit_keys_and_sends_no_kill() {
    let dir = tempfile::tempdir().unwrap();
    let typed = dir.path().join("typed");
    let (arrived, parked) = tokio::sync::oneshot::channel();
    let arrived = Arc::new(std::sync::Mutex::new(Some(arrived)));
    let (release, released) = tokio::sync::mpsc::channel(1);
    let released = Arc::new(tokio::sync::Mutex::new(released));
    let terminals = Arc::new(
        Terminals::open(dir.path(), Bus::new())
            .unwrap()
            .with_exit_hold(move || {
                let arrived = Arc::clone(&arrived);
                let released = Arc::clone(&released);
                async move {
                    arrived.lock().unwrap().take().unwrap().send(()).unwrap();
                    released.lock().await.recv().await.unwrap();
                }
            }),
    );
    let spawned = spawn_raw(
        &terminals,
        dir.path(),
        &format!("head -c 3 > {}", typed.display()),
    )
    .await;
    let kill = Arc::new(RecordedKill(typed.clone(), Default::default()));
    let mut stopping = {
        let terminals = Arc::clone(&terminals);
        let kill = Arc::clone(&kill);
        let id = spawned.id.clone();
        tokio::spawn(
            async move { crate::ending::kill_or_already_gone(&*kill, &terminals, &id).await },
        )
    };
    parked.await.unwrap();
    let premature = tokio::time::timeout(crate::KILL_WAIT_BOUND / 2, &mut stopping).await;
    release.try_send(()).unwrap();
    assert!(premature.is_err(), "stop returned before Terminal exit");
    stopping.await.unwrap().unwrap();

    assert!(
        !terminals
            .list()
            .await
            .iter()
            .any(|t| t.id == spawned.id && t.running)
    );
    assert_eq!(std::fs::read(&typed).unwrap(), b"\x03\x03\x03");
    assert!(kill.1.lock().unwrap().is_empty(), "no kill was needed");
}
#[tokio::test]
async fn a7_stop_kills_a_claude_code_that_ignores_its_exit_keys_after_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let typed = dir.path().join("typed");
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = spawn_raw(
        &terminals,
        dir.path(),
        &format!("cat > {}", typed.display()),
    )
    .await;
    let kill = RecordedKill(typed, Default::default());
    tokio::time::pause();
    let began = Instant::now();

    crate::ending::kill_or_already_gone(&kill, &terminals, &spawned.id)
        .await
        .unwrap();

    assert!(began.elapsed() >= crate::CLEAN_EXIT_BOUND);
    assert_eq!(*kill.1.lock().unwrap(), vec![b"\x03\x03\x03".to_vec()]);
}

#[tokio::test]
async fn dl11566e_a_stop_under_poll_load_replies_within_its_bound() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let typed = dir.path().join("typed");
    let script = format!("cat > {}", typed.display());
    let spawned = spawn_raw(&terminals, dir.path(), &script).await;
    let kill = RecordedKill(typed, Default::default());
    let (started, running) = std::sync::mpsc::channel();
    let polls: Vec<_> = (0..20)
        .map(|_| {
            let started = started.clone();
            crate::lane::thread("test", move || {
                let mut poll = rpc::busy::command("cat");
                poll.stdin(std::process::Stdio::piped());
                rpc::busy::counted(&mut poll, |poll| {
                    let mut child = poll.spawn().unwrap();
                    started.send(child.stdin.take().unwrap()).unwrap();
                    child.wait().unwrap()
                })
            })
            .unwrap()
        })
        .collect();
    let inputs: Vec<_> = running.iter().take(20).collect();
    tokio::time::pause();
    let began = Instant::now();

    crate::ending::kill_or_already_gone(&kill, &terminals, &spawned.id)
        .await
        .unwrap();

    let took = began.elapsed();
    assert!(
        polls.iter().all(|poll| !poll.is_finished()),
        "the polls still run"
    );
    drop(inputs);
    for poll in polls {
        poll.join().unwrap();
    }
    let bound = crate::CLEAN_EXIT_BOUND + crate::KILL_WAIT_BOUND;
    assert!(took >= crate::CLEAN_EXIT_BOUND, "the program ignored it");
    assert!(
        took <= bound + std::time::Duration::from_secs(1),
        "{took:?}"
    );
}

#[tokio::test]
async fn a45_a_stop_the_store_cannot_save_still_ends_the_agent() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let _full = refuse_rail_writes(dir.path());

    shared.stop(crate::Actor::user(), &id).await.unwrap_err();

    let runs = shared.runs();
    let Some(crate::Slot::Running(run)) = runs.slot(&id) else {
        panic!("the Agent has no run");
    };
    assert!(run.ended() && !run.closing(), "a resume finds it stopping");
}
