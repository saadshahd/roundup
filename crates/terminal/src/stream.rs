use super::*;

#[derive(Debug)]
pub struct InputEnded;

impl std::fmt::Display for InputEnded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("input ended")
    }
}

impl std::error::Error for InputEnded {}

struct EndWatch<'a> {
    inner: &'a mut dyn Write,
    ended: bool,
}

impl EndWatch<'_> {
    fn watch<T>(&mut self, result: std::io::Result<T>) -> std::io::Result<T> {
        if let Err(err) = &result {
            self.ended |= err.get_ref().is_some_and(|inner| inner.is::<InputEnded>());
        }
        result
    }
}

impl Write for EndWatch<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let result = self.inner.write(bytes);
        self.watch(result)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let result = self.inner.flush();
        self.watch(result)
    }
}

static INPUT_POOL: std::sync::LazyLock<std::io::Result<tokio::runtime::Runtime>> =
    std::sync::LazyLock::new(|| {
        tokio::runtime::Builder::new_current_thread()
            .thread_name("input-writer")
            .on_thread_start(crate::prefer_current_thread)
            .build()
    });

pub(super) async fn type_queued(
    number: u64,
    mut queued: tokio::sync::mpsc::Receiver<Input>,
    writer: Box<dyn Write + Send>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
) {
    let pool = match INPUT_POOL.as_ref() {
        Ok(pool) => pool.handle(),
        Err(err) => {
            log::warn!("terminal {number}: input stopped: {err}");
            return;
        }
    };
    let mut writer = Some(writer);
    while let Some(input) = queued.recv().await {
        let Some(mut sink) = writer.take() else {
            return;
        };
        let clock = Arc::clone(&clock);
        let Ok((sink, go_on)) = pool
            .spawn_blocking(move || {
                let go_on = type_one(number, input, &mut *sink, &*clock);
                (sink, go_on)
            })
            .await
        else {
            return;
        };
        if !go_on {
            return;
        }
        writer = Some(sink);
    }
}

pub(super) fn type_one(
    number: u64,
    input: Input,
    writer: &mut (dyn Write + Send),
    clock: &(dyn Fn() -> f64 + Send + Sync),
) -> bool {
    match input {
        Input::Bytes(bytes, samples, _permit) => {
            if let Err(err) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                log::warn!("terminal {number}: input stopped: {err}");
                return false;
            }
            let written = if samples.is_empty() {
                None
            } else {
                Some(clock())
            };
            for sample in samples {
                match sample.locked("sample lock") {
                    Ok(mut sample) => sample.written = written,
                    Err(err) => {
                        log::warn!("terminal {number}: input stopped: {err}");
                        return false;
                    }
                }
            }
        }
        Input::Effect(effect, completed) => {
            if !completed.is_closed() {
                let mut watch = EndWatch {
                    inner: writer,
                    ended: false,
                };
                let result = effect(&mut watch);
                if watch.ended {
                    return false;
                }
                let _ = completed.send(result);
            }
        }
    }
    true
}

pub(super) fn deliver(
    output: &broadcast::Sender<Chunk>,
    chunk: Chunk,
    printed: &AtomicBool,
) -> bool {
    if output.receiver_count() > 0 {
        let _ = output.send(chunk);
        return false;
    }
    if printed.load(Ordering::Relaxed) {
        return false;
    }
    printed.store(true, Ordering::SeqCst);
    let read = output.receiver_count() > 0;
    if read {
        printed.store(false, Ordering::SeqCst);
    }
    !read
}

impl Entry {
    pub(super) fn read(&self) -> Option<broadcast::Receiver<Chunk>> {
        let receiver = self.output.as_ref().map(broadcast::Sender::subscribe);
        self.printed.store(false, Ordering::SeqCst);
        receiver
    }

    pub(super) fn listed(&self) -> TerminalInfo {
        TerminalInfo {
            printed: self.printed.load(Ordering::SeqCst),
            ..self.info.clone()
        }
    }
}

pub(super) fn publish(
    shared: &Shared,
    number: u64,
    slot: slots::Slot,
    data: &[u8],
    recorder: &OnceLock<Mutex<recorder::Recording>>,
    screen: &Mutex<ScreenState>,
    output: &broadcast::Sender<Chunk>,
) -> Result<(), Error> {
    let read = data.len();
    {
        if let Some(recorder) = recorder.get() {
            let at = (shared.clock)();
            recorder.locked("recorder lock")?.read(data, at)?;
        }
        let (log, printed) = {
            let state = screen.locked("terminal screen lock")?;
            (Arc::clone(&state.log), Arc::clone(&state.printed))
        };
        let (seen, reported, offset, mut log) = {
            let mut state = screen.locked("terminal screen lock")?;
            let offset = state.after;
            #[cfg(feature = "ghostty-vt")]
            if let Some(parser) = state.ensure_parser() {
                parser.wear(*shared.scheme.locked("terminal scheme lock")?)?;
            }
            let parsed = state
                .ensure_parser()
                .map(|parser| catch_unwind(AssertUnwindSafe(|| parser.feed_seen(data))));
            let reported = state.status.feed(data, (shared.clock)());
            state.after += read as u64;
            let log = log.locked("terminal log lock")?;
            let seen = match parsed {
                Some(Ok(seen)) => {
                    for request in &seen.requests {
                        if let scheme::Request::Notices(on) = request {
                            state.scheme_notices = *on;
                        }
                    }
                    state.pass_copies(&seen);
                    seen
                }
                Some(Err(_)) => {
                    log::error!("terminal {number}: screen parser panicked; snapshots are off");
                    state.parser = ScreenParser::Failed;
                    Seen::default()
                }
                None => Seen::default(),
            };
            (seen, reported, offset, log)
        };
        log.push(data);
        let chunk = Chunk {
            offset,
            len: read as u32,
        };
        let unread = deliver(output, chunk, &printed);
        drop(log);
        if unread {
            shared.printed(number);
        }
        if shared.answer_status_query.load(Ordering::Relaxed) && !reported.reply.is_empty() {
            shared.type_into(slot, number, &reported.reply);
        }
        for records in reported.changes {
            shared.changed(number, records);
        }
        shared.answer(slot, number, &seen.requests);
        #[cfg(feature = "ghostty-vt")]
        if !seen.replies.is_empty()
            && screen
                .locked("terminal screen lock")?
                .views
                .answer(output.receiver_count())
        {
            shared.type_into(slot, number, &seen.replies);
        }
        seen.titles
            .into_iter()
            .try_for_each(|title| shared.retitle(number, title))?;
    }
    Ok(())
}

impl Shared {
    pub(super) fn printed(&self, number: u64) {
        let id = number.to_string();
        self.bus.emit(
            Actor::daemon(),
            EventData::TerminalPrinted(TerminalId { id }),
        );
    }

    pub(super) fn type_into(&self, slot: slots::Slot, number: u64, bytes: &[u8]) {
        if !slot.has(slots::Slot::RUNNING) {
            return;
        }
        let handle = match self.table() {
            Ok(table) => table.at(slot).and_then(|entry| entry.handle.clone()),
            Err(err) => {
                log::warn!("terminal {number}: reply dropped: {err}");
                return;
            }
        };
        if let Some(handle) = handle
            && let Err(err) =
                handle
                    .input
                    .try_send(Input::Bytes(Keys::from_slice(bytes), Vec::new(), None))
        {
            log::warn!("terminal {number}: scheme reply dropped: {err}");
        }
    }

    pub(super) fn answer(&self, slot: slots::Slot, number: u64, requests: &[scheme::Request]) {
        let palette = match self.scheme.locked("terminal scheme lock") {
            Ok(palette) => *palette,
            Err(err) => {
                log::warn!("terminal {number}: replies dropped: {err}");
                return;
            }
        };
        let mut replies = Keys::new();
        for request in requests {
            if let (scheme::Request::Ask(query), Some(palette)) = (request, palette) {
                palette.answer(*query, &mut replies);
            }
        }
        if !replies.is_empty() {
            self.type_into(slot, number, &replies);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::tests::ALLOCATOR;
    use stats_alloc::Region;

    struct Landing(std::sync::mpsc::Sender<Vec<u8>>);

    impl Write for Landing {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.send(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn tip1_a_full_blocking_pool_leaves_terminal_input_flowing() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(1)
            .build()
            .unwrap();
        let (unblock, blocked) = std::sync::mpsc::channel::<()>();
        let (busy, started) = std::sync::mpsc::channel();
        runtime.spawn_blocking(move || {
            busy.send(()).unwrap();
            let _ = blocked.recv();
        });
        started.recv().unwrap();
        let (input, queued) = tokio::sync::mpsc::channel(crate::UNREAD_BYTES);
        let (landed, arrivals) = std::sync::mpsc::channel();
        runtime.spawn(type_queued(
            1,
            queued,
            Box::new(Landing(landed)),
            Arc::new(|| 0.0),
        ));
        input
            .blocking_send(Input::Bytes(Keys::from_slice(b"k"), Vec::new(), None))
            .unwrap();
        let arrived = arrivals.recv_timeout(Duration::from_secs(5));
        drop(unblock);
        runtime.shutdown_background();
        assert_eq!(arrived, Ok(b"k".to_vec()));
    }

    #[test]
    fn tl8932c_publish_releases_the_screen_lock_before_the_log_append() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let screen = Arc::new(Mutex::new(ScreenState::new(80, 24)));
        let (output, mut listener) = broadcast::channel::<Chunk>(256);
        let seen = Arc::clone(&screen);
        let received = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&received);
        let (free, allocated) = std::thread::scope(|scope| {
            let listening = scope.spawn(move || {
                let mut free = Vec::with_capacity(256);
                while let Ok(chunk) = listener.blocking_recv() {
                    free.push((chunk.len as usize, seen.try_lock().is_ok()));
                    counted.fetch_add(1, Ordering::SeqCst);
                }
                free
            });
            let chunk: Vec<u8> = b"x\r".iter().copied().cycle().take(8192).collect();
            let mut published = 0;
            let mut publish = |data: &[u8]| {
                publish(
                    &terminals.shared,
                    1,
                    slots::Slot::VACANT,
                    data,
                    &OnceLock::new(),
                    &screen,
                    &output,
                )
                .unwrap();
                published += 1;
                while received.load(Ordering::SeqCst) < published {
                    std::thread::yield_now();
                }
            };
            for _ in 0..200 {
                publish(&chunk);
            }
            let region = Region::new(ALLOCATOR);
            publish(&chunk);
            let allocated = region.change().allocations;
            drop(output);
            (listening.join().unwrap(), allocated)
        });
        assert_eq!(free.len(), 201);
        assert!(free.iter().all(|(len, free)| *len == 8192 && *free));
        #[cfg(not(feature = "ghostty-vt"))]
        assert_eq!(allocated, 0, "a chunk allocated {allocated} times");
        #[cfg(feature = "ghostty-vt")]
        let _ = allocated;
    }

    #[test]
    fn tl8932e_a_snapshot_cut_never_lies_beyond_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let screen = Arc::new(Mutex::new(ScreenState::new(80, 24)));
        let (output, _listener) = broadcast::channel::<Chunk>(256);
        std::thread::scope(|scope| {
            let publishing = scope.spawn(|| {
                for _ in 0..2000 {
                    publish(
                        &terminals.shared,
                        1,
                        slots::Slot::VACANT,
                        b"hello\r\n",
                        &OnceLock::new(),
                        &screen,
                        &output,
                    )
                    .unwrap();
                }
            });
            while !publishing.is_finished() {
                let state = screen.lock().unwrap();
                let after = Terminals::settled_after(&state).unwrap();
                assert_eq!(after, state.after);
                state.log.lock().unwrap().raw(after).unwrap();
            }
            publishing.join().unwrap();
        });
    }
}
