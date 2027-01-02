use super::*;
use crate::reconcile::{Listed, Step, apply, reconcile};

pub struct Adopted {
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub program: String,
    pub machine: Option<String>,
    pub draft: Draft,
    pub found: bool,
}

pub(super) fn resume_after(path: &Path) -> u64 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map_or(1, |last| last + 1)
}

fn incarnation_of(terminal: &Value) -> Result<String, Error> {
    identity::kept_incarnation(terminal).map_or_else(identity::fresh_incarnation, Ok)
}

impl Terminals {
    pub(crate) fn allocate(&self) -> u64 {
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        if let Err(err) = std::fs::write(&self.high_water, number.to_string()) {
            log::warn!("terminal {number}: high-water not saved: {err}");
        }
        number
    }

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
        let (conn, host) = match &params.machine {
            Some(machine) => {
                remote::check_machine(machine)?;
                let (conn, host) = self.remote_with_host(machine).await?;
                (conn, Some(host))
            }
            None => {
                if !Path::new(&params.cwd).is_dir() {
                    return Err(invalid(format!("cwd is not a directory: {}", params.cwd)));
                }
                (self.core().await?, None)
            }
        };
        let number = self.allocate();
        let shared = self.shares_core.load(Ordering::Relaxed);
        if !shared
            && let Some(Listed { address, .. }) =
                self.labelled_program(&conn, labels.as_ref()).await
        {
            let got = conn
                .call("terminal.get", serde_json::json!({"terminal": address}))
                .await
                .unwrap_or_default();
            let pid = got
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|pid| u32::try_from(pid).ok());
            let incarnation = incarnation_of(&got)?;
            let adopted = Adopted {
                cwd: params.cwd,
                cols: params.cols,
                rows: params.rows,
                program: program_name(params.command.as_deref()),
                machine: params.machine,
                draft: Draft::Unknown,
                found: true,
            };
            return self
                .adopt(
                    conn,
                    host,
                    address,
                    pid,
                    adopted,
                    owner,
                    number,
                    incarnation,
                )
                .await;
        }
        let incarnation = identity::fresh_incarnation()?;
        let ran = host::run(
            &conn,
            &self.shared,
            &params,
            number,
            labels.as_ref(),
            &incarnation,
        )
        .await?;
        let core_id = ran
            .get("address")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::internal("terminal.run answered no address"))?
            .to_owned();
        let pid = ran
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok());
        self.adopt(
            conn,
            host,
            core_id,
            pid,
            Adopted {
                cwd: params.cwd,
                cols: params.cols,
                rows: params.rows,
                program: program_name(params.command.as_deref()),
                machine: params.machine,
                draft: Draft::Clear,
                found: false,
            },
            owner,
            number,
            incarnation,
        )
        .await
    }

    pub async fn live_program(
        &self,
        machine: Option<&str>,
        project: &str,
        agent: &str,
    ) -> Option<Listed> {
        let conn = match machine {
            Some(machine) => self.remote(machine).await.ok()?,
            None => self.core().await.ok()?,
        };
        crate::reconcile::for_agent(&conn, project, agent)
            .await
            .ok()
            .flatten()
    }

    async fn labelled_program(&self, conn: &herdr::Conn, labels: Option<&Value>) -> Option<Listed> {
        let label = |key: &str| labels?.get(key)?.as_str();
        let (project, agent) = (
            label(crate::reconcile::PROJECT)?,
            label(crate::reconcile::AGENT)?,
        );
        crate::reconcile::for_agent(conn, project, agent)
            .await
            .ok()
            .flatten()
    }

    pub async fn reconcile_open(
        &self,
        project: &str,
        agents: &[String],
    ) -> Result<(Vec<Step>, Vec<Listed>), Error> {
        let conn = self.core().await?;
        let (listed, steps) = reconcile(&conn, project, agents)
            .await
            .map_err(|err| Error::core(&err))?;
        let (mut done, mut live) = (Vec::new(), Vec::new());
        for step in steps {
            match &step {
                Step::End(_) => {}
                Step::Remove(address) => self.keep_finished(&conn, address).await?,
                Step::Attach(address) => {
                    live.extend(listed.iter().find(|t| &t.address == address).cloned());
                    continue;
                }
                Step::Start(_) => continue,
            }
            apply(&conn, &step).await.map_err(|err| Error::core(&err))?;
            done.push(step);
        }
        Ok((done, live))
    }

    pub async fn reconcile_at_open(
        &self,
        project: &str,
        agents: &[String],
    ) -> Result<(Vec<Step>, Vec<Listed>), Error> {
        if self.core.conn.lock().await.is_none()
            && (cfg!(feature = "test-support") || !self.earlier_session_may_exist())
        {
            return Ok(Default::default());
        }
        self.reconcile_open(project, agents).await
    }

    fn earlier_session_may_exist(&self) -> bool {
        if cfg!(feature = "test-support") {
            return crate::host::kept_programs_tmp(None).is_some();
        }
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let tmpdir = std::env::var_os("TMPDIR").map(std::path::PathBuf::from);
        core_session_may_exist(
            self.core.bin.as_deref(),
            home.as_deref(),
            tmpdir.as_deref(),
            &self.core.session,
        )
    }

    pub async fn restore_user_shells(&self, project: &str, data: &str, owners: &[String]) -> usize {
        if self.core.conn.lock().await.is_none() && !self.earlier_session_may_exist() {
            return 0;
        }
        let Ok(conn) = self.core().await else {
            return 0;
        };
        let Ok(owned) = crate::reconcile::list_owned(&conn, project, data).await else {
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
                let _ = apply(&conn, &step).await;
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
                found: true,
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

    async fn keep_finished(&self, conn: &Arc<herdr::Conn>, address: &str) -> Result<(), Error> {
        let got = conn
            .call("terminal.get", serde_json::json!({"terminal": address}))
            .await
            .map_err(|err| Error::core(&err))?;
        let text = |key: &str| got.get(key).and_then(Value::as_str).map(str::to_owned);
        let number = self.allocate();
        let mut spawned = self
            .adopt(
                Arc::clone(conn),
                None,
                address.to_owned(),
                None,
                Adopted {
                    cwd: text("cwd").unwrap_or_default(),
                    cols: 80,
                    rows: 24,
                    program: text("program").unwrap_or_else(|| "terminal".to_owned()),
                    machine: None,
                    draft: Draft::Unknown,
                    found: true,
                },
                None,
                number,
                incarnation_of(&got)?,
            )
            .await?;
        let exited = async {
            while let Ok(event) = spawned.events.recv().await {
                if matches!(event.as_ref(), EventData::TerminalExited(_)) {
                    break;
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(5), exited).await;
        Ok(())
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
                found: true,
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
                self.core.conn.lock().await.take();
                self.look_up_core_terminal(core_id, machine).await?
            }
            looked_up => looked_up,
        };
        let got =
            got.map_err(|err| Error::not_found(format!("terminal {core_id} ({})", err.code())))?;
        if got.get("state").and_then(Value::as_str) != Some("live") {
            return Err(Error::not_found(format!("terminal {core_id} is not live")));
        }
        let pid = got
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok());
        let number = self.allocate();
        let incarnation = incarnation_of(&got)?;
        self.adopt(
            conn,
            host,
            core_id.to_owned(),
            pid,
            adopted,
            owner,
            number,
            incarnation,
        )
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
            None => (self.core().await?, None),
        };
        let got = conn
            .call("terminal.get", serde_json::json!({"terminal": core_id}))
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
        incarnation: String,
    ) -> Result<Spawned, Error> {
        let params = adopted;
        let stream = conn
            .attach(
                &core_id,
                params.cols,
                params.rows,
                SNAPSHOT_SCROLLBACK as u32,
            )
            .await
            .map_err(|err| Error::core(&err))?;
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
        screen.locked("terminal screen lock")?.found = params.found;
        let log = Arc::clone(&screen.locked("terminal screen lock")?.log);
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
        let (sender, events) = broadcast::channel(EVENT_BACKLOG);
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
                    },
                    events: sender,
                    output: Some(output.clone()),
                    handle: Some(Arc::clone(&handle)),
                    read_only: false,
                    screen: Arc::clone(&screen),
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
        let reach = match machine.zip(host) {
            Some((machine, host)) => remote::Reach::Machine {
                remotes: Arc::clone(&self.remotes),
                machine,
                host,
            },
            None => remote::Reach::Local(Arc::downgrade(&self.core)),
        };
        let relink = remote::relink(
            Arc::new(reach),
            core_id.clone(),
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
                    host::finished_code(&conn, &core_id, Duration::from_millis(100)).await
                }
                Err(err) => {
                    log::warn!("terminal {number}: output stopped: {err}");
                    Some(i32::MAX)
                }
            };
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

async fn reopen_once<T, Op, Fut, Re, ReFut, Dropped>(mut op: Op, reopen: Re) -> Result<T, Error>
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

fn core_session_may_exist(
    core_bin: Option<&Path>,
    home: Option<&Path>,
    tmpdir: Option<&Path>,
    session: &str,
) -> bool {
    if core_bin != Some(Path::new("herdr-core")) {
        return true;
    }
    if tmpdir.is_some_and(|dir| dir.join("herdr-core-persist").exists()) {
        return true;
    }
    let Some(home) = home.filter(|dir| !dir.as_os_str().is_empty()) else {
        return true;
    };
    let config = home.join(".config/herdr-core/config.toml");
    if config.exists() {
        match std::fs::read_to_string(&config) {
            Ok(body) if !body.contains("socket") => {}
            _ => return true,
        }
    }
    home.join(".local/state/herdr-core").join(session).exists()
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

    #[test]
    fn mc52_empty_core_session_skips_open_reconcile() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let tmp = dir.path().join("tmp");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        let default = Some(Path::new("herdr-core"));

        assert!(!core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        assert!(core_session_may_exist(
            Some(Path::new("/custom/core")),
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        assert!(core_session_may_exist(default, None, Some(&tmp), "roundup"));

        let config_dir = home.join(".config/herdr-core");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.toml"), "notes = false\n").unwrap();
        assert!(!core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));

        std::fs::write(config_dir.join("config.toml"), "socket = \"/tmp/x.sock\"\n").unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        std::fs::remove_file(config_dir.join("config.toml")).unwrap();

        std::fs::write(tmp.join("herdr-core-persist"), "").unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        std::fs::remove_file(tmp.join("herdr-core-persist")).unwrap();

        std::fs::create_dir_all(home.join(".local/state/herdr-core/roundup")).unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
    }
}
