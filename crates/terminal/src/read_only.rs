use super::*;

impl Terminals {
    pub fn open_read_only(&self, owner: &str, cols: u16, rows: u16) -> Result<String, RpcError> {
        Ok(self.open_read_only_in(owner, cols, rows)?)
    }

    fn open_read_only_in(&self, owner: &str, cols: u16, rows: u16) -> Result<String, Error> {
        window(cols, rows)?;
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(Error::internal)?;
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let (output, _) = broadcast::channel(OUTPUT_BACKLOG);
        self.shared.table()?.insert(
            number,
            Entry {
                pid: None,
                info: TerminalInfo {
                    program_pid: None,
                    id: number.to_string(),
                    incarnation: nonce.iter().map(|byte| format!("{byte:02x}")).collect(),
                    cwd: String::new(),
                    title: None,
                    program: "claude".to_owned(),
                    running: true,
                    exit_code: None,
                    owner: Some(owner.to_owned()),
                    status: None,
                },
                events,
                output: Some(output),
                handle: None,
                read_only: true,
                screen: Arc::new(Mutex::new(ScreenState::new(cols, rows))),
                last_user_input: None,
            },
        );
        self.shared
            .bus
            .emit(Actor::daemon(), EventData::TerminalChanged);
        Ok(number.to_string())
    }

    pub fn append(&self, id: &str, bytes: &[u8]) -> Result<(), RpcError> {
        Ok(self.append_in(id, bytes)?)
    }

    fn append_in(&self, id: &str, bytes: &[u8]) -> Result<(), Error> {
        let number = parse_terminal_number(id)?;
        let (screen, output) = {
            let table = self.shared.table()?;
            let entry = table
                .get(&number)
                .ok_or_else(|| Error::not_found(format!("terminal {id}")))?;
            if !entry.read_only {
                return Err(Error::conflict(format!("terminal {id} has a PTY")));
            }
            (Arc::clone(&entry.screen), entry.output.clone())
        };
        let mut state = screen.locked("terminal screen lock")?;
        let offset = state.after;
        let parsed = state.ensure_parser().map(|parser| {
            catch_unwind(AssertUnwindSafe(|| {
                parser.process(bytes);
            }))
        });
        if matches!(parsed, Some(Err(_))) {
            log::error!("terminal {number}: screen parser panicked; snapshots are off");
            state.parser = ScreenParser::Failed;
        }
        state.after += bytes.len() as u64;
        let log = Arc::clone(&state.log);
        let mut log = log.locked("terminal log lock")?;
        drop(state);
        log.push(bytes);
        if let Some(output) = output
            && output.receiver_count() > 0
        {
            let _ = output.send(Chunk {
                offset,
                len: bytes.len() as u32,
            });
        }
        Ok(())
    }

    pub(super) fn refuse_read_only(&self, id: &str) -> Result<(), Error> {
        self.refuse_read_only_at(id, self.slot(id)?)
    }

    pub(super) fn refuse_read_only_at(&self, id: &str, slot: slots::Slot) -> Result<(), Error> {
        if slot.has(slots::Slot::READ_ONLY) {
            return Err(Error::conflict(format!("terminal {id} is read-only")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tl8932e_a_read_only_snapshot_cut_never_lies_beyond_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Arc::new(Terminals::open(dir.path(), rpc::Bus::new()).unwrap());
        let id = terminals.open_read_only("owner", 80, 24).unwrap();
        let screen = terminals.screen(&id).unwrap();
        let appending = {
            let (terminals, id) = (Arc::clone(&terminals), id.clone());
            std::thread::spawn(move || {
                for _ in 0..2000 {
                    terminals.append(&id, b"hello\r\n").unwrap();
                }
            })
        };
        while !appending.is_finished() {
            let state = screen.lock().unwrap();
            let after = Terminals::settled_after(&state).unwrap();
            assert_eq!(after, state.after);
            state.log.lock().unwrap().raw(after).unwrap();
        }
        appending.join().unwrap();
    }

    #[test]
    fn gt8_the_screen_engine_serves_reads_and_snapshots_through_the_daemon_path() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let id = terminals.open_read_only("owner", 20, 4).unwrap();
        terminals
            .append(&id, "\x1b[1;31mred\x1b[0m 漢字\r\nnext".as_bytes())
            .unwrap();
        let screen = terminals.read_screen(&id, None).unwrap();
        assert_eq!((screen.cols, screen.rows), (20, 4));
        assert_eq!(screen.lines, ["red 漢字", "next"]);
        let snapshot = terminals.snapshot(&id).unwrap();
        assert_eq!((snapshot.cols, snapshot.rows), (20, 4));
        assert!(!snapshot.data.is_empty());
    }
}
