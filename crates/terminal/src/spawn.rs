use super::*;
use crate::core::{id_in_core, in_own_session, joined};
use crate::reconcile::{AGENT, Listed, PROJECT, Step, apply, for_agent, reconcile};

const TITLE_BACKLOG: usize = 64;

pub struct Adopted {
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub program: String,
    pub machine: Option<String>,
    pub draft: Draft,
}

impl Terminals {
    pub fn was_removed(&self, id: &str) -> bool {
        let Ok(number) = parse_terminal_number(id) else {
            return false;
        };
        let present = self
            .shared
            .table()
            .is_ok_and(|table| table.get(&number).is_some());
        !present && number < self.next.load(Ordering::SeqCst)
    }

    pub(super) fn evict_for_cap(&self, owner: &str) -> Result<bool, Error> {
        let mut table = self.shared.table()?;
        let parked: Vec<(u64, bool)> = table
            .iter()
            .filter(|(_, entry)| entry.info.owner.as_deref() == Some(owner))
            .map(|(number, entry)| (*number, entry.handle.is_none()))
            .collect();
        if parked.len() < OWNED_CAP {
            return Ok(false);
        }
        let oldest_exited = parked
            .iter()
            .find(|(_, exited)| *exited)
            .map(|(number, _)| *number);
        match oldest_exited {
            Some(number) => {
                table.remove(&number);
                self.shared.changed(number, Vec::new());
                Ok(true)
            }
            None => Err(Error::conflict(format!(
                "{owner} already runs {OWNED_CAP} terminals"
            ))),
        }
    }

    #[async_recursion::async_recursion]
    pub(super) async fn start(
        &self,
        params: SpawnParams,
        owner: Option<String>,
        labels: Option<Value>,
    ) -> Result<Spawned, Error> {
        reopen_once(
            || self.start_once(params.clone(), owner.clone(), labels.clone()),
            || async { self.core.conn.lock().await.take() },
        )
        .await
    }

    async fn start_once(
        &self,
        params: SpawnParams,
        owner: Option<String>,
        labels: Option<Value>,
    ) -> Result<Spawned, Error> {
        check_program(&params)?;
        window(params.cols, params.rows)?;
        let remote = match &params.machine {
            Some(machine) => {
                remote::check_machine(machine)?;
                Some(self.remote_with_host(machine).await?)
            }
            None if Path::new(&params.cwd).is_dir() => None,
            None => return Err(invalid(format!("cwd is not a directory: {}", params.cwd))),
        };
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let adopted = |draft| Adopted {
            cwd: params.cwd.clone(),
            cols: params.cols,
            rows: params.rows,
            program: program_name(params.command.as_deref()),
            machine: params.machine.clone(),
            draft,
        };
        if !self.shares_core.load(Ordering::Relaxed)
            && let Some(Listed { address, .. }) = self
                .labelled_program(remote.as_ref().map(|(conn, _)| conn), labels.as_ref())
                .await?
        {
            let (conn, host) = match remote {
                Some((conn, host)) => (conn, Some(host)),
                None => (self.core.at(&address).await?, None),
            };
            let id = id_in_core(&address, host.as_deref());
            let pid = conn
                .call("terminal.get", serde_json::json!({"terminal": id}))
                .await
                .ok()
                .and_then(|got| pid_of(&got));
            let adopted = adopted(Draft::Unknown);
            return self
                .adopt(conn, host, address, pid, adopted, owner, number)
                .await;
        }
        let (session, conn, host) = match remote {
            Some((conn, host)) => (None, conn, Some(host)),
            None => {
                let (session, conn) = self.core.start(labels.as_ref()).await?;
                (session, conn, None)
            }
        };
        let started = async {
            let ran = host::run(&conn, &self.shared, &params, number, labels.as_ref()).await?;
            let id = ran
                .get("address")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::internal("terminal.run answered no address"))?;
            let core_id = joined(session.as_deref(), id);
            let (pid, adopted) = (pid_of(&ran), adopted(Draft::Clear));
            self.adopt(conn, host, core_id, pid, adopted, owner, number)
                .await
        };
        let started = started.await;
        if started.is_err()
            && let Some(session) = &session
            && let Err(err) = self.core.end(session).await
        {
            log::warn!("session {session} did not end after a failed start: {err}");
        }
        started
    }

    pub async fn live_program(
        &self,
        machine: Option<&str>,
        project: &str,
        agent: &str,
    ) -> Result<Option<Listed>, RpcError> {
        let remote = match machine {
            Some(machine) => Some(self.remote(machine).await?),
            None => None,
        };
        Ok(self.program_of(remote.as_ref(), project, agent).await?)
    }

    pub fn remember_program(&self, core_id: &str, project: &str, agent: &str) {
        let held = serde_json::json!({PROJECT: project, AGENT: agent});
        self.core.remember_program(core_id, held);
    }

    async fn labelled_program(
        &self,
        remote: Option<&Arc<herdr::Conn>>,
        labels: Option<&Value>,
    ) -> Result<Option<Listed>, Error> {
        let label = |key: &str| labels?.get(key)?.as_str();
        let (Some(project), Some(agent)) = (label(PROJECT), label(AGENT)) else {
            return Ok(None);
        };
        self.program_of(remote, project, agent).await
    }

    async fn program_of(
        &self,
        remote: Option<&Arc<herdr::Conn>>,
        project: &str,
        agent: &str,
    ) -> Result<Option<Listed>, Error> {
        match remote {
            Some(conn) => for_agent(&**conn, project, agent).await,
            None => for_agent(&self.core, project, agent).await,
        }
    }

    pub async fn reconcile_open(
        &self,
        project: &str,
        agents: &[String],
    ) -> Result<(Vec<Step>, Vec<Listed>), Error> {
        let (listed, steps) = reconcile(&self.core, project, agents).await?;
        let (mut done, mut live) = (Vec::new(), Vec::new());
        for step in steps {
            let address = match &step {
                Step::End(address) | Step::Remove(address) => address,
                Step::Attach(address) => {
                    live.extend(listed.iter().find(|t| &t.address == address).cloned());
                    continue;
                }
                Step::Start(_) => continue,
            };
            match self.settle(&step, address).await {
                Ok(()) => done.push(step),
                Err(err) if in_own_session(address) => {
                    log::warn!("terminal {address} is not settled: {err}");
                }
                Err(err) => return Err(err),
            }
        }
        Ok((done, live))
    }

    async fn settle(&self, step: &Step, address: &str) -> Result<(), Error> {
        if matches!(step, Step::Remove(_))
            && let Err(err) = self.keep_finished(address).await
        {
            log::warn!("terminal {address} ended and its last screen is lost: {err}");
        }
        apply(&self.core, step).await
    }

    pub async fn reconcile_at_open(
        &self,
        project: &str,
        agents: &[String],
    ) -> Result<(Vec<Step>, Vec<Listed>), Error> {
        if !self.core.is_connected().await
            && (cfg!(feature = "test-support") || !self.core.may_hold_programs().await)
        {
            return Ok(Default::default());
        }
        self.reconcile_open(project, agents).await
    }

    pub async fn restore_user_shells(&self, project: &str, data: &str, owners: &[String]) -> usize {
        if !self.core.may_hold_programs().await {
            return 0;
        }
        self.core.clear_unused_later();
        let Ok(owned) = crate::reconcile::list_owned(&self.core, project, data).await else {
            return 0;
        };
        let mut restored = 0;
        for shell in owned {
            let known = shell.owner == project || owners.contains(&shell.owner);
            if shell.finished || !known {
                let step = if shell.finished {
                    Step::Remove(shell.address)
                } else {
                    Step::End(shell.address)
                };
                let _ = apply(&self.core, &step).await;
                continue;
            }
            let known_here = self.shared.table().is_ok_and(|table| {
                table.iter().any(|(_, e)| {
                    e.handle
                        .as_ref()
                        .is_some_and(|h| h.core_id == shell.address)
                })
            });
            if known_here {
                continue;
            }
            let adopted = Adopted {
                cwd: shell.cwd,
                cols: 80,
                rows: 24,
                program: shell.program,
                machine: None,
                draft: Draft::Unknown,
            };
            if self
                .reattach(&shell.address, adopted, Some(shell.owner))
                .await
                .is_ok()
            {
                restored += 1;
            }
        }
        if restored > 0 {
            self.shared
                .bus
                .emit(Actor::daemon(), EventData::TerminalChanged);
        }
        restored
    }

    async fn keep_finished(&self, address: &str) -> Result<(), Error> {
        let conn = self.core.at(address).await?;
        let got = conn
            .call(
                "terminal.get",
                serde_json::json!({"terminal": id_in_core(address, None)}),
            )
            .await
            .map_err(|err| Error::core(&err))?;
        let text = |key: &str| got.get(key).and_then(Value::as_str).map(str::to_owned);
        let size = |key: &str| u16::try_from(got.get(key)?.as_u64()?).ok();
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        self.adopt(
            conn,
            None,
            address.to_owned(),
            None,
            Adopted {
                cwd: text("cwd").unwrap_or_default(),
                cols: size("cols").unwrap_or(80),
                rows: size("rows").unwrap_or(24),
                program: text("program").unwrap_or_else(|| "terminal".to_owned()),
                machine: None,
                draft: Draft::Unknown,
            },
            None,
            number,
        )
        .await
        .map(drop)
    }

    pub fn core_record(&self, id: &str) -> Result<Option<(String, Adopted)>, Error> {
        let Ok(number) = id.parse::<u64>() else {
            return Ok(None);
        };
        let table = self.shared.table()?;
        let Some(entry) = table.get(&number) else {
            return Ok(None);
        };
        let Some(handle) = &entry.handle else {
            return Ok(None);
        };
        let screen = entry.screen.locked("screen")?;
        Ok(Some((
            handle.core_id.clone(),
            Adopted {
                cwd: entry.info.cwd.clone(),
                cols: screen.cols,
                rows: screen.rows,
                program: entry.info.program.clone(),
                machine: handle.machine.clone(),
                draft: handle.line.draft(),
            },
        )))
    }

    pub async fn reattach(
        &self,
        core_id: &str,
        adopted: Adopted,
        owner: Option<String>,
    ) -> Result<Spawned, Error> {
        window(adopted.cols, adopted.rows)?;
        let machine = adopted.machine.as_deref();
        let (conn, host, got) = match self.look_up_core_terminal(core_id, machine).await? {
            (_, _, Err(err)) if machine.is_none() && is_core_loss(&Error::core(&err)) => {
                self.core.drop_conn(core_id).await?;
                self.look_up_core_terminal(core_id, machine).await?
            }
            looked_up => looked_up,
        };
        let got = got.map_err(|err| match err {
            herdr::Error::Rpc(_) => {
                Error::not_found(format!("terminal {core_id} ({})", err.code()))
            }
            silent => Error::core(&silent),
        })?;
        if got.get("state").and_then(Value::as_str) != Some("live") {
            return Err(Error::not_found(format!("terminal {core_id} is not live")));
        }
        let pid = pid_of(&got);
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        self.adopt(conn, host, core_id.to_owned(), pid, adopted, owner, number)
            .await
    }

    async fn look_up_core_terminal(
        &self,
        core_id: &str,
        machine: Option<&str>,
    ) -> Result<
        (
            Arc<herdr::Conn>,
            Option<String>,
            Result<Value, herdr::Error>,
        ),
        Error,
    > {
        let (conn, host) = match machine {
            Some(machine) => {
                remote::check_machine(machine)?;
                let (conn, host) = self.remote_with_host(machine).await?;
                (conn, Some(host))
            }
            None => (self.core.at(core_id).await?, None),
        };
        let got = conn
            .call(
                "terminal.get",
                serde_json::json!({"terminal": id_in_core(core_id, host.as_deref())}),
            )
            .await;
        Ok((conn, host, got))
    }

    #[allow(clippy::too_many_arguments)]
    async fn adopt(
        &self,
        conn: Arc<herdr::Conn>,
        host: Option<String>,
        core_id: String,
        pid: Option<u32>,
        adopted: Adopted,
        owner: Option<String>,
        number: u64,
    ) -> Result<Spawned, Error> {
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(Error::internal)?;
        let incarnation = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let params = adopted;
        let id = id_in_core(&core_id, host.as_deref()).to_owned();
        let stream = conn
            .attach(&id, params.cols, params.rows, SNAPSHOT_SCROLLBACK as u32)
            .await;
        let stream = match stream {
            Err(herdr::Error::Rpc(err)) if err.kind == "finished" => {
                return self
                    .show_finished(&conn, &id, &core_id, params, owner, number)
                    .await;
            }
            stream => stream.map_err(|err| Error::core(&err))?,
        };
        let link = Arc::new(Mutex::new(Link {
            conn: Arc::clone(&conn),
            tx: stream.sender(),
            unsent: params.machine.is_none().then(Vec::new),
        }));
        let writer: Box<dyn Write + Send> = Box::new(host::StreamWriter(Arc::clone(&link)));
        let writer = match &self.input_writer {
            Some(adapt) => adapt(writer),
            None => writer,
        };
        let screen = Arc::new(Mutex::new(ScreenState::new(params.cols, params.rows)));
        let (log, printed) = {
            let state = screen.locked("terminal screen lock")?;
            (Arc::clone(&state.log), Arc::clone(&state.printed))
        };
        let (ended, program_ended) = watch::channel(false);
        let (output, output_receiver) = broadcast::channel(OUTPUT_BACKLOG);
        let (input, queued) = tokio::sync::mpsc::channel(UNREAD_BYTES);
        let recorder = Arc::new(OnceLock::new());
        let machine = params.machine;
        let handle = Arc::new(Handle {
            link: Arc::clone(&link),
            core_id: core_id.clone(),
            machine: machine.clone(),
            input,
            unread: Arc::new(tokio::sync::Semaphore::new(UNREAD_BYTES)),
            ended: program_ended.clone(),
            recorder,
            line: draft::Line::new(params.draft),
        });
        let (sender, events) = broadcast::channel(TITLE_BACKLOG);
        {
            let mut ends = self
                .shared
                .program_ends
                .locked("terminal program ends lock")?;
            slots::put(&mut ends, number, Some(program_ended));
        }
        let slot = self
            .shared
            .table()?
            .insert(
                number,
                Entry {
                    pid,
                    info: TerminalInfo {
                        program_pid: pid,
                        id: number.to_string(),
                        incarnation,
                        cwd: params.cwd,
                        title: None,
                        program: params.program,
                        running: true,
                        exit_code: None,
                        owner,
                        status: None,
                        printed: false,
                    },
                    events: sender,
                    output: Some(output.clone()),
                    handle: Some(Arc::clone(&handle)),
                    read_only: false,
                    screen: Arc::clone(&screen),
                    printed,
                },
            )
            .with(slots::Slot::RUNNING);
        self.shared.mark_stopping(slot, false);
        let input_clock = Arc::clone(&self.shared.clock);
        tokio::spawn(stream::type_queued(number, queued, writer, input_clock));
        let shared = Arc::clone(&self.shared);
        let exit_hold = self.exit_hold.clone();
        let files = machine
            .is_some()
            .then(|| pictures::fetch_on(Arc::clone(&link)));
        let core = machine.is_none().then(|| Arc::downgrade(&self.core));
        let reach = match machine.zip(host) {
            Some((machine, host)) => remote::Reach::Machine {
                remotes: Arc::clone(&self.remotes),
                machine,
                host,
            },
            None => remote::Reach::Local(Arc::downgrade(&self.core), core_id.clone()),
        };
        let relink = remote::relink(
            Arc::new(reach),
            id.clone(),
            Arc::clone(&link),
            Arc::clone(&screen),
        );
        let recorder = Arc::clone(&handle.recorder);
        tokio::spawn(async move {
            let closed = host::feed(
                &shared, number, slot, stream, relink, files, &recorder, &screen, &output,
            )
            .await;
            let code = match closed {
                Ok(Some(code)) => Some(code),
                Ok(None) => {
                    let conn = link.lock().map_or(conn, |link| Arc::clone(&link.conn));
                    host::finished_code(&conn, &id, Duration::from_millis(100)).await
                }
                Err(err) => {
                    log::warn!("terminal {number}: output stopped: {err}");
                    Some(i32::MAX)
                }
            };
            if let Some(core) = core.and_then(|core| core.upgrade()) {
                core.end_after_exit(&core_id).await;
            }
            ended.send_replace(true);
            if let Ok(mut ends) = shared.program_ends.locked("terminal program ends lock") {
                slots::put(&mut ends, number, None);
            }
            shared.mark_stopping(slot, false);
            if let Some(hold) = exit_hold {
                hold().await;
            }
            drop(output);
            stopped(number, "exit not published", shared.finish(number, code));
        });
        Ok(Spawned {
            id: number.to_string(),
            events,
            output: OutputStream {
                receiver: output_receiver,
                log: Arc::clone(&log),
                next: 0,
                after_gap: None,
            },
        })
    }
}

impl Terminals {
    async fn show_finished(
        &self,
        conn: &herdr::Conn,
        id: &str,
        core_id: &str,
        adopted: Adopted,
        owner: Option<String>,
        number: u64,
    ) -> Result<Spawned, Error> {
        let ask = async |method: &str, params: Value| {
            conn.call(method, params)
                .await
                .map_err(|err| Error::core(&err))
        };
        let got = ask("terminal.get", serde_json::json!({"terminal": id})).await?;
        let left = serde_json::json!({"terminal": id, "lines": SNAPSHOT_SCROLLBACK});
        let left = ask("terminal.read", left).await?;
        let text = |from: &Value, key: &str| {
            let text = from.get(key).and_then(Value::as_str);
            text.unwrap_or_default().to_owned()
        };
        let (title, text) = (text(&got, "title"), text(&left, "text"));
        let is_local = adopted.machine.is_none();
        let shown = self.open_text(number, adopted, owner)?;
        let lines = text.trim_end_matches('\n').replace('\n', "\r\n");
        self.append_in(&shown.id, lines.as_bytes())?;
        if is_local {
            self.core.end_after_exit(core_id).await;
        }
        if let Some(entry) = self.shared.table()?.get_mut(&number) {
            entry.read_only = false;
        }
        if !title.is_empty() {
            self.shared.retitle(number, title)?;
        }
        self.shared.finish(number, host::exit_code(&got))?;
        Ok(shown)
    }
}

fn pid_of(terminal: &Value) -> Option<u32> {
    let pid = terminal.get("pid")?.as_u64()?;
    u32::try_from(pid).ok()
}

pub(super) fn check_program(params: &SpawnParams) -> Result<(), Error> {
    let argv = params.command.as_deref().unwrap_or_default();
    if params.command.is_some() && argv.first().is_none_or(String::is_empty) {
        return Err(invalid("command must start with a program name"));
    }
    let env = params.env.iter().flat_map(|(name, value)| [name, value]);
    if argv.iter().chain(env).any(|text| text.contains('\0')) {
        return Err(invalid("command and env must not contain NUL"));
    }
    if params
        .env
        .keys()
        .any(|name| name.is_empty() || name.contains('='))
    {
        return Err(invalid("env names must be non-empty and contain no '='"));
    }
    Ok(())
}

fn program_name(command: Option<&[String]>) -> String {
    let shell = std::env::var("SHELL").ok();
    basename(
        command
            .and_then(<[String]>::first)
            .or(shell.as_ref())
            .map(String::as_str),
    )
}

pub(crate) fn basename(path: Option<&str>) -> String {
    path.and_then(|path| Path::new(path).file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("terminal")
        .to_string()
}

pub(super) const OTHER_TERMINALS: &[&str] = &[
    "CLAUDE_CODE_FORCE_TERMINAL_IMAGES",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERM_SESSION_ID",
    "TERMINFO",
    "TERMINAL_EMULATOR",
    "GHOSTTY_RESOURCES_DIR",
    "GHOSTTY_BIN_DIR",
    "GHOSTTY_SHELL_FEATURES",
    "KITTY_WINDOW_ID",
    "KITTY_PID",
    "KITTY_INSTALLATION_DIR",
    "KITTY_PUBLIC_KEY",
    "WEZTERM_EXECUTABLE",
    "WEZTERM_PANE",
    "WEZTERM_UNIX_SOCKET",
    "ITERM_SESSION_ID",
    "ITERM_PROFILE",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "VTE_VERSION",
    "KONSOLE_VERSION",
    "KONSOLE_DBUS_SESSION",
    "KONSOLE_DBUS_SERVICE",
    "WT_SESSION",
    "WT_PROFILE_ID",
    "ALACRITTY_LOG",
    "ALACRITTY_SOCKET",
    "ALACRITTY_WINDOW_ID",
    "WARP_IS_LOCAL_SHELL_SESSION",
    "TMUX",
    "TMUX_PANE",
    "STY",
];

fn is_core_loss(error: &Error) -> bool {
    matches!(error, Error::Internal(text)
        if ["core_closed", "core_silent", "core_missing"].iter().any(|code| text.starts_with(code)))
}

pub(super) async fn reopen_once<T, Op, Fut, Re, ReFut, Dropped>(
    mut op: Op,
    reopen: Re,
) -> Result<T, Error>
where
    Op: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, Error>>,
    Re: FnOnce() -> ReFut,
    ReFut: std::future::Future<Output = Dropped>,
{
    match op().await {
        Err(error) if is_core_loss(&error) => {
            reopen().await;
            op().await
        }
        other => other,
    }
}

#[cfg(test)]
mod reopen_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn u7191e_a_closed_core_connection_is_reopened_and_the_start_retried_once() {
        let (runs, reopened) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let out = reopen_once(
            || async {
                if runs.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(Error::internal("core_closed: the core closed"))
                } else {
                    Ok(7)
                }
            },
            || async { reopened.fetch_add(1, Ordering::SeqCst) },
        )
        .await;
        assert_eq!(out.unwrap(), 7);
        assert_eq!(
            (runs.load(Ordering::SeqCst), reopened.load(Ordering::SeqCst)),
            (2, 1)
        );
    }

    #[tokio::test]
    async fn u7191e_a_second_core_failure_is_not_retried_again() {
        let runs = AtomicUsize::new(0);
        let out: Result<(), Error> = reopen_once(
            || async {
                runs.fetch_add(1, Ordering::SeqCst);
                Err(Error::internal("core_silent: no answer"))
            },
            || async {},
        )
        .await;
        assert!(out.is_err());
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
