#![allow(clippy::disallowed_methods)]
use super::*;

impl Terminals {
    pub fn last_user_input_in_owned_by(&self, owner: &str) -> Option<tokio::time::Instant> {
        let table = self.shared.table().ok()?;
        table
            .values()
            .filter(|entry| entry.info.running && entry.info.owner.as_deref() == Some(owner))
            .filter_map(|entry| entry.handle.as_ref()?.line.last_key())
            .max()
    }

    #[cfg(feature = "test-support")]
    pub fn with_test_input(mut self, writer: impl Write + Send + 'static) -> Self {
        self.test_input = Some(Mutex::new(Box::new(writer)));
        self
    }

    pub async fn write(&self, id: &str, bytes: &[u8]) -> Result<(), RpcError> {
        Ok(self.write_at(id, bytes, (self.shared.clock)(), false)?)
    }

    pub async fn write_user(&self, id: &str, bytes: &[u8]) -> Result<(), RpcError> {
        Ok(self.write_at(id, bytes, (self.shared.clock)(), true)?)
    }

    pub(super) fn write_at(
        &self,
        id: &str,
        bytes: &[u8],
        received: f64,
        user: bool,
    ) -> Result<(), Error> {
        let slot = self.slot(id)?;
        self.refuse_read_only_at(id, slot)?;
        let handle = self.running_at(id, slot)?;
        if user && let Some(entered) = draft::typed(bytes) {
            if handle.line.key(entered) {
                self.shared.drafts.notify_one();
            }
            self.shared.keys.notify_one();
        }
        let samples = match handle.recorder.get() {
            Some(recorder) => recorder.locked("recorder lock")?.receive(bytes, received)?,
            None => Vec::new(),
        };
        handle.enqueue(id, Input::Bytes(Keys::from_slice(bytes), samples, None))
    }

    pub async fn write_completed(&self, id: &str, bytes: Keys) -> Result<(), RpcError> {
        self.write_with(id, move |writer| {
            writer
                .write_all(&bytes)
                .and_then(|()| writer.flush())
                .map_err(|err| {
                    Error::unknown_outcome(format!(
                        "Terminal write may be partial: {err}; do not retry"
                    ))
                    .into()
                })
        })
        .await
    }

    pub async fn write_when_clear(
        &self,
        id: &str,
        quiet: Duration,
        effect: impl FnOnce(&mut dyn Write) -> Result<(), RpcError> + Send + 'static,
    ) -> Result<Result<(), Wait>, RpcError> {
        let handle = self.handle(id);
        let wait = Arc::new(OnceLock::new());
        let seen = Arc::clone(&wait);
        self.write_with(id, move |writer| {
            match handle
                .as_ref()
                .and_then(|handle| handle.line.wait(tokio::time::Instant::now(), quiet))
            {
                Some(why) => {
                    let _ = seen.set(why);
                    Ok(())
                }
                None => effect(writer),
            }
        })
        .await?;
        Ok(wait.get().copied().map_or(Ok(()), Err))
    }

    pub async fn write_with(
        &self,
        id: &str,
        effect: impl FnOnce(&mut dyn Write) -> Result<(), RpcError> + Send + 'static,
    ) -> Result<(), RpcError> {
        #[cfg(feature = "test-support")]
        if let Some(writer) = &self.test_input {
            if let Ok(slot) = self.slot(id) {
                self.refuse_read_only_at(id, slot)?;
            }
            return effect(&mut **writer.locked("test input lock")?);
        }
        let slot = self.slot(id)?;
        self.refuse_read_only_at(id, slot)?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        let effect = move |writer: &mut dyn Write| effect(writer).map_err(Error::from);
        self.running_at(id, slot)?
            .enqueue(id, Input::Effect(Box::new(effect), tx))?;
        let result = rx.await.map_err(|_| {
            Error::unknown_outcome(
                "Terminal input ended before reporting its physical effect; do not retry",
            )
        })?;
        Ok(result?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
    use std::alloc::System;

    #[global_allocator]
    pub(crate) static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn tl8932d_a_key_allocates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let id = terminals.open_read_only("8932", 80, 24).unwrap();
        let conn = Arc::new(
            crate::host::tests::fake_core(Vec::new(), serde_json::json!({"exit_code": 0})).await,
        );
        let stream = conn.attach("t", 80, 24, 0).await.unwrap();
        let (input, mut queued) = tokio::sync::mpsc::channel(UNREAD_BYTES);
        let (_ended, program_ended) = watch::channel(false);
        let number: u64 = id.parse().unwrap();
        {
            let mut table = terminals.shared.table().unwrap();
            let entry = table.get_mut(&number).unwrap();
            entry.read_only = false;
            entry.handle = Some(Arc::new(Handle {
                link: Arc::new(Mutex::new(Link {
                    conn: Arc::clone(&conn),
                    tx: stream.sender(),
                    unsent: None,
                })),
                core_id: "t".to_owned(),
                machine: None,
                input,
                unread: Arc::new(tokio::sync::Semaphore::new(UNREAD_BYTES)),
                ended: program_ended,
                recorder: Arc::new(OnceLock::new()),
                line: crate::draft::Line::new(crate::Draft::Clear),
            }));
        }
        let keys: Vec<u8> = (0..1100).map(|n| b"abcdefgh \x7f\r"[n % 11]).collect();
        let written = Arc::new(Mutex::new(Vec::with_capacity(keys.len())));
        let mut sink = Sink(Arc::clone(&written));
        let clock = || 0.0;
        let mut type_key = |key: &[u8]| {
            terminals.write_at(&id, key, 0.0, true).unwrap();
            let Ok(next) = queued.try_recv() else {
                panic!("no input queued")
            };
            assert!(crate::stream::type_one(number, next, &mut sink, &clock));
        };
        keys[..100].chunks(1).for_each(&mut type_key);
        let region = Region::new(ALLOCATOR);
        keys[100..].chunks(1).for_each(&mut type_key);
        let allocated = region.change().allocations;
        assert_eq!(allocated, 0, "1000 keys allocated {allocated} times");
        assert_eq!(*written.lock().unwrap(), keys);
    }

    struct Gated {
        gate: Option<std::sync::mpsc::Receiver<()>>,
        written: Arc<Mutex<Vec<u8>>>,
        wrote: tokio::sync::mpsc::UnboundedSender<()>,
    }

    impl Write for Gated {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if let Some(gate) = self.gate.take() {
                let _ = gate.recv();
            }
            self.written.lock().unwrap().extend_from_slice(bytes);
            let _ = self.wrote.send(());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    type Wrote = tokio::sync::mpsc::UnboundedReceiver<()>;

    async fn gated() -> (
        Terminals,
        String,
        std::sync::mpsc::Sender<()>,
        Arc<Mutex<Vec<u8>>>,
        Wrote,
        tempfile::TempDir,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let id = terminals.open_read_only("11066", 80, 24).unwrap();
        let conn = Arc::new(
            crate::host::tests::fake_core(Vec::new(), serde_json::json!({"exit_code": 0})).await,
        );
        let stream = conn.attach("t", 80, 24, 0).await.unwrap();
        let (input, queued) = tokio::sync::mpsc::channel(UNREAD_BYTES);
        let (_ended, program_ended) = watch::channel(false);
        let number: u64 = id.parse().unwrap();
        let (release, gate) = std::sync::mpsc::channel();
        let written = Arc::new(Mutex::new(Vec::new()));
        let (wrote, seen) = tokio::sync::mpsc::unbounded_channel();
        let writer = Gated {
            wrote,
            gate: Some(gate),
            written: Arc::clone(&written),
        };
        tokio::spawn(crate::stream::type_queued(
            number,
            queued,
            Box::new(writer),
            Arc::new(|| 0.0),
        ));
        {
            let mut table = terminals.shared.table().unwrap();
            let entry = table.get_mut(&number).unwrap();
            entry.read_only = false;
            entry.handle = Some(Arc::new(Handle {
                link: Arc::new(Mutex::new(Link {
                    conn,
                    tx: stream.sender(),
                    unsent: None,
                })),
                core_id: "t".to_owned(),
                machine: None,
                input,
                unread: Arc::new(tokio::sync::Semaphore::new(UNREAD_BYTES)),
                ended: program_ended,
                recorder: Arc::new(OnceLock::new()),
                line: crate::draft::Line::new(crate::Draft::Clear),
            }));
        }
        (terminals, id, release, written, seen, dir)
    }

    async fn settled(seen: &mut Wrote, written: &Mutex<Vec<u8>>, len: usize) {
        while written.lock().unwrap().len() < len {
            seen.recv().await.unwrap();
        }
    }

    #[tokio::test]
    async fn ti11066a_a_burst_behind_a_slow_write_is_accepted_in_order() {
        let (terminals, id, release, written, mut seen, _dir) = gated().await;
        terminals.write(&id, b"a").await.unwrap();
        let burst: Vec<u8> = (0..64).map(|n| b'b' + n % 20).collect();
        for byte in &burst {
            terminals.write(&id, &[*byte]).await.unwrap();
        }
        release.send(()).unwrap();
        settled(&mut seen, &written, 65).await;
        let mut expected = b"a".to_vec();
        expected.extend_from_slice(&burst);
        assert_eq!(*written.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn ti11066b_a_stalled_writer_refuses_past_the_byte_bound_then_recovers() {
        let (terminals, id, release, written, mut seen, _dir) = gated().await;
        terminals.write(&id, b"a").await.unwrap();
        let fill = vec![b'f'; UNREAD_BYTES - 1];
        terminals.write(&id, &fill).await.unwrap();
        let refused = terminals.write(&id, b"xy").await.unwrap_err();
        assert_eq!(
            refused.message,
            format!("terminal {id} is not reading its input")
        );
        release.send(()).unwrap();
        settled(&mut seen, &written, UNREAD_BYTES).await;
        let mut expected = b"a".to_vec();
        expected.extend_from_slice(&fill);
        assert_eq!(*written.lock().unwrap(), expected);
        terminals.write(&id, b"z").await.unwrap();
        settled(&mut seen, &written, UNREAD_BYTES + 1).await;
        assert_eq!(written.lock().unwrap().last(), Some(&b'z'));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn tg6_user_keys_after_effect() {
        let (terminals, id, release, written, mut seen, _dir) = gated().await;
        release.send(()).unwrap();
        let terminals = Arc::new(terminals);
        let (started, effect_started) = tokio::sync::oneshot::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let typing = {
            let (terminals, id) = (Arc::clone(&terminals), id.clone());
            tokio::spawn(async move {
                terminals
                    .write_when_clear(&id, Duration::ZERO, move |writer| {
                        writer.write_all(b"[paste]").unwrap();
                        started.send(()).unwrap();
                        wait.recv().unwrap();
                        writer.write_all(b"\r").unwrap();
                        Ok(())
                    })
                    .await
            })
        };
        effect_started.await.unwrap();
        terminals.write_user(&id, b"u").await.unwrap();
        go.send(()).unwrap();
        assert_eq!(typing.await.unwrap().unwrap(), Ok(()));
        settled(&mut seen, &written, 9).await;
        assert_eq!(*written.lock().unwrap(), b"[paste]\ru");

        let wait = terminals
            .write_when_clear(&id, Duration::ZERO, |writer| {
                writer.write_all(b"[again]").unwrap();
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(wait, Err(Wait::Draft));
        assert_eq!(*written.lock().unwrap(), b"[paste]\ru");
    }
}
