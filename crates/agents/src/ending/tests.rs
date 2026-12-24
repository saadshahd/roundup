use std::sync::Arc;

use contracts::EventData;
use contracts::terminal::{ExitedEvent, SpawnParams, TitleEvent};
use rpc::Bus;

use terminal::Terminals;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::TryRecvError;

use tokio::time::Instant;

use crate::tests::*;
/// A lag skips the events it dropped, but must not end the wait on its own: only
/// `TerminalExited` may. With capacity 1, every send before a read overwrites the one before
/// it, so the receiver sees exactly one `Lagged`, then the last message sent.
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

    // Had the lag ended the wait instead of being skipped past, `TerminalExited` would still
    // be sitting unread here.
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}
/// An ordinary event (a title change, say output) must not end the wait on its own: only
/// `TerminalExited` may. A large capacity means both sends land without a lag, so a mutant
/// that returns on any `Ok(_)` would stop at the title and leave `TerminalExited` unread.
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

    // Had the title event ended the wait, `TerminalExited` would still be sitting unread here.
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}
/// A kill that fails must return its error at once, not wait for an exit event from a program
/// the kill never touched: a real Terminal that ignores its exit keys proves the wait after the
/// kill is skipped, since it would otherwise run out `KILL_WAIT_BOUND` before returning. The
/// program reads raw, so the exit keys are input to it and not a signal.
#[tokio::test]
async fn kill_or_already_gone_returns_a_failed_kills_error_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = spawn_raw(&terminals, dir.path(), "sleep 30").await;
    // The core starts on real time; only the waits after it run on the paused clock.
    tokio::time::pause();
    let began = Instant::now();

    let err = crate::ending::kill_or_already_gone(&FailingKill, &terminals, &spawned.id)
        .await
        .unwrap_err();

    assert_eq!(err.code, rpc::code::INTERNAL);
    assert!(began.elapsed() < crate::CLEAN_EXIT_BOUND + crate::KILL_WAIT_BOUND / 2);
}

/// What a kill finds of the program's input when it is asked to kill.
struct RecordedKill(std::path::PathBuf, std::sync::Mutex<Vec<Vec<u8>>>);

#[async_trait::async_trait]
impl crate::KillsTerminals for RecordedKill {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        // The core's connection tasks write after `Terminals::write` returns, so each wait
        // yields to them on the one thread the paused clock runs on.
        for _ in 0..100 {
            let seen = std::fs::read(&self.0).unwrap_or_default();
            if seen.len() >= crate::claude_code::EXIT_PRESSES {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            tokio::task::yield_now().await;
        }
        self.1
            .lock()
            .unwrap()
            .push(std::fs::read(&self.0).unwrap_or_default());
        Ok(())
    }
}

/// Spawn `script` once its terminal reads raw, so `^C` reaches it as input, not as SIGINT.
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
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    spawned
}

/// A7: stopping an Agent whose Claude Code exits on its exit keys types them into its
/// Terminal and sends no signal, so Claude Code counts the end as a clean one.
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
    // Hold Terminal publication after process exit: cleanup must still await its event.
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

/// A7: a Claude Code that ignores its exit keys is killed once `CLEAN_EXIT_BOUND` has passed,
/// after all three keys were typed, and the failure is reported on stderr.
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
