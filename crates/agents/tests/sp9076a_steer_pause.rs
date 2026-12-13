#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agents::claude_code::steer_bytes;
use agents::claude_code::submit::write_submitted;
use contracts::terminal::SpawnParams;
use rpc::Bus;
use terminal::Terminals;

type Log = Arc<Mutex<Vec<(Instant, Vec<u8>)>>>;

struct Recording<'a> {
    inner: &'a mut dyn Write,
    log: Log,
}

impl Write for Recording<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.log
            .lock()
            .unwrap()
            .push((Instant::now(), bytes.to_vec()));
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sp9076a_steer_to_many_terminals_stalls_no_timer() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Arc::new(Terminals::open(dir.path(), Bus::new()).unwrap());
    let mut ids = Vec::new();
    for _ in 0..4 {
        let one = terminals
            .spawn(SpawnParams {
                cwd: dir.path().to_string_lossy().into_owned(),
                command: Some(vec!["/bin/cat".into()]),
                env: BTreeMap::new(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            })
            .await
            .unwrap();
        ids.push(one.id);
    }

    let ticking = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let timer = {
        let ticking = Arc::clone(&ticking);
        tokio::spawn(async move {
            let tick = Duration::from_millis(10);
            let mut worst = Duration::ZERO;
            let mut every = tokio::time::interval_at(tokio::time::Instant::now() + tick, tick);
            while ticking.load(std::sync::atomic::Ordering::Relaxed) {
                let due = every.tick().await;
                worst = worst.max(tokio::time::Instant::now() - due);
            }
            worst
        })
    };

    let bytes = steer_bytes("hello");
    let mut steers = Vec::new();
    let mut logs = Vec::new();
    for id in &ids {
        let log: Log = Log::default();
        logs.push(Arc::clone(&log));
        let (terminals, id, bytes) = (Arc::clone(&terminals), id.clone(), bytes.clone());
        steers.push(tokio::spawn(async move {
            terminals
                .write_with(&id, move |writer| {
                    let mut recording = Recording { inner: writer, log };
                    write_submitted(&mut recording, &bytes, None)
                        .map_err(|err| rpc::RpcError::unknown_outcome(err.to_string()))
                })
                .await
        }));
    }
    for steer in steers {
        steer.await.unwrap().unwrap();
    }
    ticking.store(false, std::sync::atomic::Ordering::Relaxed);
    let worst = timer.await.unwrap();
    assert!(
        worst <= Duration::from_millis(50),
        "a timer tick ran {worst:?} late"
    );

    let (paste, _) = bytes.split_at(bytes.len() - 1);
    for log in logs {
        let log = log.lock().unwrap();
        let written: Vec<&[u8]> = log.iter().map(|(_, b)| b.as_slice()).collect();
        assert_eq!(
            written,
            [paste, b"\r".as_slice()],
            "paste, then \\r, nothing between"
        );
        let gap = log[1].0 - log[0].0;
        assert!(
            gap >= Duration::from_millis(100),
            "\\r came {gap:?} after the paste"
        );
    }
    for id in &ids {
        terminals.kill(id).await.unwrap();
    }
}
