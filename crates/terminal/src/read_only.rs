use super::*;

impl Terminals {
    pub fn open_read_only(&self, owner: &str, cols: u16, rows: u16) -> Result<String, RpcError> {
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        let shown = Adopted {
            cwd: String::new(),
            cols,
            rows,
            program: "claude".to_owned(),
            machine: None,
            draft: Draft::Unknown,
        };
        Ok(self.open_text(number, shown, Some(owner.to_owned()))?.id)
    }

    pub(super) fn open_text(
        &self,
        number: u64,
        shown: Adopted,
        owner: Option<String>,
    ) -> Result<Spawned, Error> {
        window(shown.cols, shown.rows)?;
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(Error::internal)?;
        let (sender, events) = broadcast::channel(EVENT_BACKLOG);
        let (output, receiver) = broadcast::channel(OUTPUT_BACKLOG);
        let screen = ScreenState::new(shown.cols, shown.rows);
        let log = Arc::clone(&screen.log);
        self.shared.table()?.insert(
            number,
            Entry {
                pid: None,
                info: TerminalInfo {
                    program_pid: None,
                    id: number.to_string(),
                    incarnation: nonce.iter().map(|byte| format!("{byte:02x}")).collect(),
                    cwd: shown.cwd,
                    title: None,
                    program: shown.program,
                    running: true,
                    exit_code: None,
                    owner,
                    status: None,
                    printed: false,
                },
                events: sender,
                output: Some(output),
                handle: None,
                read_only: true,
                printed: Arc::clone(&screen.printed),
                screen: Arc::new(Mutex::new(screen)),
            },
        );
        self.shared
            .bus
            .emit(Actor::daemon(), EventData::TerminalChanged);
        Ok(Spawned {
            id: number.to_string(),
            events,
            output: OutputStream {
                receiver,
                log,
                next: 0,
                after_gap: None,
            },
        })
    }

    pub fn append(&self, id: &str, bytes: &[u8]) -> Result<(), RpcError> {
        Ok(self.append_in(id, bytes)?)
    }

    pub(super) fn append_in(&self, id: &str, bytes: &[u8]) -> Result<(), Error> {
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
        let parsed = state
            .ensure_parser()
            .map(|parser| catch_unwind(AssertUnwindSafe(|| parser.feed_seen(bytes))));
        match parsed {
            Some(Ok(seen)) => state.pass_copies(&seen),
            Some(Err(_)) => {
                log::error!("terminal {number}: screen parser panicked; snapshots are off");
                state.parser = ScreenParser::Failed;
            }
            None => {}
        }
        state.after += bytes.len() as u64;
        let (log, printed) = (Arc::clone(&state.log), Arc::clone(&state.printed));
        let mut log = log.locked("terminal log lock")?;
        drop(state);
        log.push(bytes);
        let chunk = Chunk {
            offset,
            len: bytes.len() as u32,
        };
        let unread = output.is_some_and(|output| stream::deliver(&output, chunk, &printed));
        drop(log);
        if unread {
            self.shared.printed(number);
        }
        Ok(())
    }

    #[cfg(feature = "test-support")]
    pub fn resize_read_only(&self, id: &str, cols: u16, rows: u16) -> Result<(), RpcError> {
        let screen = self.screen(id)?;
        screen.locked("terminal screen lock")?.resize(cols, rows);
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
        std::thread::scope(|scope| {
            let appending = scope.spawn(|| {
                for _ in 0..2000 {
                    terminals.append(&id, b"hello\r\n").unwrap();
                }
            });
            while !appending.is_finished() {
                let state = screen.lock().unwrap();
                let after = Terminals::settled_after(&state).unwrap();
                assert_eq!(after, state.after);
                state.log.lock().unwrap().raw(after).unwrap();
            }
            appending.join().unwrap();
        });
    }
}
