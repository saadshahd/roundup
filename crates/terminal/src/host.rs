use super::spawn::{OTHER_TERMINALS, check_program};
use super::*;

pub(super) type Relink = Box<
    dyn FnMut() -> std::pin::Pin<Box<dyn Future<Output = Option<herdr::Stream>> + Send>> + Send,
>;
const SEAM_QUIET: Duration = Duration::from_millis(300);

struct StreamReader {
    stream: herdr::Stream,
    closed: Option<Value>,
    relink: Option<Relink>,
    seam: reattach::Seam,
}

impl StreamReader {
    async fn next(&mut self) -> Option<Option<herdr::Ev>> {
        if !self.seam.waiting() {
            return Some(self.stream.next().await);
        }
        tokio::time::timeout(SEAM_QUIET, self.stream.next())
            .await
            .ok()
    }

    async fn relinked(&mut self) -> bool {
        let Some(relink) = self.relink.as_mut() else {
            return false;
        };
        let Some(stream) = relink().await else {
            return false;
        };
        self.stream = stream;
        self.seam.reattached();
        true
    }

    fn delivered(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        if self.relink.is_some() {
            self.seam.delivered(&bytes);
        }
        bytes
    }

    async fn frame(&mut self) -> Option<Vec<u8>> {
        loop {
            let bytes = match self.next().await {
                None => {
                    let repaint = self.seam.give_up();
                    self.delivered(repaint)
                }
                Some(Some(herdr::Ev::Data(bytes))) if self.relink.is_some() => {
                    let out = self.seam.feed(bytes.into());
                    self.delivered(out)
                }
                Some(Some(herdr::Ev::Data(bytes))) => bytes.into(),
                Some(Some(herdr::Ev::Resize(..))) => continue,
                Some(Some(herdr::Ev::Close(reason))) => {
                    if connection_lost(&reason) && self.relinked().await {
                        continue;
                    }
                    self.closed = Some(reason);
                    return None;
                }
                Some(None) => {
                    if self.relinked().await {
                        continue;
                    }
                    return None;
                }
            };
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
}

fn connection_lost(reason: &Value) -> bool {
    reason.get("reason").and_then(Value::as_str) == Some("connection_lost")
}

pub(super) struct StreamWriter(pub(super) Arc<Mutex<Link>>);

impl Write for StreamWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Ok(link) = self.0.lock() {
            link.tx.send(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn exit_code(reason: &Value) -> Option<i32> {
    reason
        .get("exit_code")
        .and_then(Value::as_i64)
        .and_then(|code| i32::try_from(code).ok())
}

pub(super) async fn finished_code(
    conn: &herdr::Conn,
    terminal: &str,
    settle: Duration,
) -> Option<i32> {
    tokio::time::sleep(settle).await;
    let got = conn
        .call("terminal.get", serde_json::json!({"terminal":terminal}))
        .await
        .ok()?;
    exit_code(&got)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn feed(
    shared: &Shared,
    number: u64,
    slot: slots::Slot,
    stream: herdr::Stream,
    relink: Option<Relink>,
    remote: Option<pictures::Fetch>,
    recorder: &OnceLock<Mutex<recorder::Recording>>,
    screen: &Mutex<ScreenState>,
    output: &broadcast::Sender<Chunk>,
) -> Result<Option<i32>, Error> {
    let mut cutter = pictures::Cutter::open(shared, number, remote, screen)?;
    let mut reader = StreamReader {
        stream,
        closed: None,
        relink,
        seam: reattach::Seam::default(),
    };
    while let Some(frame) = reader.frame().await {
        for cut in cutter.feed(&frame).await.chunks(READ_CHUNK) {
            stream::publish(shared, number, slot, cut, recorder, screen, output)?;
        }
        if !shared.is_stopping(slot) {
            tokio::task::yield_now().await;
        }
    }
    Ok(reader.closed.as_ref().and_then(exit_code))
}

pub(super) const SESSION: &str = "roundup";

pub(super) fn core_command(
    core: &str,
    vars: &BTreeMap<String, String>,
    session: &str,
) -> Vec<String> {
    let mut argv = vec!["env".to_owned(), "-i".to_owned()];
    argv.extend(vars.iter().map(|(name, value)| format!("{name}={value}")));
    argv.extend([
        core.to_owned(),
        "connect".to_owned(),
        "--session".to_owned(),
        session.to_owned(),
    ]);
    argv
}

fn core_vars(scratch: Option<&std::path::Path>) -> BTreeMap<String, String> {
    ["PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL"]
        .into_iter()
        .filter_map(|name| Some((name.to_owned(), std::env::var(name).ok()?)))
        .chain(crate::core_tmpdir::core_tmpdir(
            std::env::var("TMPDIR").ok(),
        ))
        .chain(test_vars())
        .chain(scratch.map(|dir| ("HOME".to_owned(), dir.to_string_lossy().into_owned())))
        .chain(kept_programs_tmp(scratch))
        .collect()
}

#[cfg(feature = "test-support")]
fn kept_programs_tmp(scratch: Option<&std::path::Path>) -> Option<(String, String)> {
    let process = std::env::var_os("TMPDIR").map(std::path::PathBuf::from);
    let dir = scratch
        .map(std::path::Path::to_path_buf)
        .into_iter()
        .chain(process)
        .find(|dir| dir.join("herdr-core-persist").exists())?;
    Some(("TMPDIR".to_owned(), dir.to_string_lossy().into_owned()))
}

#[cfg(not(feature = "test-support"))]
fn kept_programs_tmp(_: Option<&std::path::Path>) -> Option<(String, String)> {
    None
}

#[cfg(feature = "test-support")]
fn test_vars() -> impl Iterator<Item = (String, String)> {
    std::env::vars().filter(|(name, _)| {
        name.starts_with("FAKE_CLAUDE_")
            || name.starts_with("ROUNDUP_")
            || name == "CLAUDE_CONFIG_DIR"
    })
}

#[cfg(not(feature = "test-support"))]
fn test_vars() -> impl Iterator<Item = (String, String)> {
    std::iter::empty()
}

pub(super) fn default_core() -> Option<std::path::PathBuf> {
    #[cfg(feature = "test-support")]
    {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors()
            .skip(1)
            .take(2)
            .map(|dir| dir.join("herdr-core-test"))
            .find(|core| core.is_file())
    }
    #[cfg(not(feature = "test-support"))]
    Some("herdr-core".into())
}

#[cfg(feature = "test-support")]
pub(super) fn scratch_home() -> std::io::Result<tempfile::TempDir> {
    tempfile::Builder::new().prefix("roundup-core-").tempdir()
}

fn runnable(program: &str, env: &BTreeMap<String, String>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let executable = |path: &std::path::Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return executable(std::path::Path::new(program));
    }
    let path = env.get("PATH").map_or("", String::as_str);
    std::env::split_paths(path).any(|dir| executable(&dir.join(program)))
}

fn scrub_holder_env(env: &BTreeMap<String, String>, argv: Vec<String>) -> Vec<String> {
    const SCRIPT: &str = r#"keep=" $1 "; shift
for name in $(env | sed -n 's/^\(\(CLAUDE_CONFIG_DIR\|ROUNDUP_[A-Za-z0-9_]*\|FAKE_CLAUDE_[A-Za-z0-9_]*\)\)=.*/\1/p'); do
  case "$keep" in *" $name "*) ;; *) unset "$name" ;; esac
done
exec "$@""#;
    let names = env.keys().cloned().collect::<Vec<_>>().join(" ");
    let mut wrapped: Vec<String> = ["/bin/sh", "-c", SCRIPT, "sh", &names]
        .into_iter()
        .map(str::to_owned)
        .collect();
    wrapped.extend(argv);
    wrapped
}

impl Terminals {
    pub fn machine_reachability(&self) -> BTreeMap<String, bool> {
        self.remotes.reachability()
    }

    pub async fn machine_load(&self) -> Result<MachineLoad, RpcError> {
        let hosts = self.machine_hosts().await?;
        self.load_among(hosts).await
    }

    pub async fn require_reachable(&self, machine: &str) -> Result<(), RpcError> {
        match tokio::time::timeout(PICK_TIMEOUT, self.remote(machine)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(RpcError::new(
                rpc::code::CONFLICT,
                format!("machine {machine} is unreachable; the start picked no other"),
            )),
        }
    }

    pub(super) async fn load_among(
        &self,
        hosts: Vec<(String, String)>,
    ) -> Result<MachineLoad, RpcError> {
        let (mut mac, mut live) = (0, BTreeMap::<String, usize>::new());
        for entry in self.shared.table()?.values() {
            if !entry.info.running {
                continue;
            }
            match entry.handle.as_ref().and_then(|h| h.machine.clone()) {
                Some(machine) => *live.entry(machine).or_default() += 1,
                None => mac += 1,
            }
        }
        let probes: Vec<_> = hosts
            .into_iter()
            .map(|(name, host)| {
                let remotes = Arc::clone(&self.remotes);
                let count = live.get(&name).copied().unwrap_or(0);
                tokio::spawn(async move {
                    let reachable = tokio::time::timeout(PICK_TIMEOUT, remotes.conn(&name, &host))
                        .await
                        .is_ok_and(|conn| conn.is_ok());
                    (name, reachable.then_some(count))
                })
            })
            .collect();
        let mut machines = Vec::new();
        for probe in probes {
            machines.extend(probe.await.ok());
        }
        Ok(MachineLoad { mac, machines })
    }

    pub fn with_core(mut self, binary: impl Into<std::path::PathBuf>) -> Self {
        self.core_bin = Some(binary.into());
        self
    }

    pub fn with_session(mut self, session: impl Into<String>) -> Self {
        self.session = session.into();
        self
    }

    pub async fn restart_core(&self) -> Result<(), Error> {
        #[cfg(feature = "test-support")]
        {
            let Some(home) = self.scratch.get() else {
                return Ok(());
            };
            let upgrade = home.path().join("herdr-core-upgrade");
            std::fs::write(&upgrade, "").map_err(Error::internal)?;
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            let gone = async {
                while upgrade.exists() {
                    tick.tick().await;
                }
            };
            tokio::time::timeout(Duration::from_secs(5), gone)
                .await
                .map_err(|_| Error::internal("the test core did not restart"))
        }
        #[cfg(not(feature = "test-support"))]
        {
            let Some(core_bin) = &self.core_bin else {
                return Err(Error::core(&herdr::Error::Missing));
            };
            let mut vars = core_vars(None);
            vars.insert("HC_SESSION".to_owned(), self.session.clone());
            let mut command = rpc::busy::async_command("env");
            command
                .arg("-i")
                .args(vars.iter().map(|(name, value)| format!("{name}={value}")))
                .arg(core_bin)
                .args(["server", "restart"])
                .kill_on_drop(true);
            let done = tokio::time::timeout(CORE_TIMEOUT, command.output())
                .await
                .map_err(|_| Error::core(&herdr::Error::TimedOut))?
                .map_err(Error::internal)?;
            if !done.status.success() {
                return Err(Error::internal(format!(
                    "core_error: restart failed: {}",
                    String::from_utf8_lossy(&done.stderr).trim()
                )));
            }
            Ok(())
        }
    }

    #[cfg(feature = "test-support")]
    pub fn refuse_saves(&self) -> std::io::Result<()> {
        let Some(home) = self.scratch.get() else {
            return Err(std::io::Error::other("no test core scratch"));
        };
        std::fs::write(home.path().join("herdr-core-refuse-saves"), "")
    }

    #[cfg(feature = "test-support")]
    pub fn scratch_file(&self, name: &str) -> Option<std::path::PathBuf> {
        self.scratch.get().map(|home| home.path().join(name))
    }

    #[cfg(feature = "test-support")]
    pub fn keep_programs_across_restarts(&self) -> std::io::Result<()> {
        let home = match self.scratch.get() {
            Some(home) => home,
            None => {
                let home = scratch_home()?;
                self.scratch.get_or_init(|| home)
            }
        };
        std::fs::write(home.path().join("herdr-core-persist"), "")
    }

    pub(super) async fn core(&self) -> Result<Arc<herdr::Conn>, Error> {
        let mut slot = self.core.lock().await;
        if let Some(conn) = slot.as_ref().filter(|conn| !conn.is_closed()) {
            return Ok(Arc::clone(conn));
        }
        let Some(core_bin) = &self.core_bin else {
            return Err(Error::internal(
                "test_core_missing: herdr-core-test is not beside the test binary",
            ));
        };
        #[cfg(feature = "test-support")]
        let (scratch, session) = {
            let home = match self.scratch.get() {
                Some(home) => home,
                None => {
                    let home = scratch_home().map_err(Error::internal)?;
                    self.scratch.get_or_init(|| home)
                }
            };
            (
                Some(home.path()),
                format!("{}-test-{}", self.session, std::process::id()),
            )
        };
        #[cfg(not(feature = "test-support"))]
        let (scratch, session) = (None, self.session.clone());
        let vars = core_vars(scratch);
        if which::which_in(
            core_bin,
            vars.get("PATH"),
            std::env::current_dir().unwrap_or_default(),
        )
        .is_err()
        {
            return Err(Error::core(&herdr::Error::Missing));
        }
        let argv = core_command(&core_bin.to_string_lossy(), &vars, &session);
        let mut command = rpc::busy::async_command("env");
        command.args(argv.iter().skip(1));
        let conn = herdr::Conn::spawn(command, CORE_TIMEOUT)
            .await
            .map(Arc::new)
            .map_err(|err| Error::core(&err))?;
        record_core(&conn, &session).await;
        *slot = Some(Arc::clone(&conn));
        Ok(conn)
    }
}

const PICK_TIMEOUT: Duration = Duration::from_secs(5);

pub struct MachineLoad {
    pub mac: usize,
    pub machines: Vec<(String, Option<usize>)>,
}

pub(super) const CORE_TIMEOUT: Duration = Duration::from_secs(15);

pub(super) fn run_params(
    shared: &Shared,
    params: &SpawnParams,
    number: u64,
    labels: Option<&Value>,
) -> Value {
    let remote = params.machine.is_some();
    let mut env: BTreeMap<String, String> = match remote {
        true => BTreeMap::new(),
        false => std::env::vars().collect(),
    };
    env.extend(params.env.clone());
    let mut removed: Vec<&str> = shared.clean_env.iter().map(String::as_str).collect();
    removed.extend(params.unset.iter().map(String::as_str));
    removed.extend(OTHER_TERMINALS.iter().copied());
    removed.sort_unstable();
    removed.dedup();
    for name in &removed {
        env.remove(*name);
    }
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("CLAUDE_CODE_FORCE_SYNC_OUTPUT".into(), "1".into());
    env.insert("ROUNDUP_TERMINAL".into(), number.to_string());
    let mut argv = Vec::new();
    match &params.command {
        Some(command) => argv.extend(command.iter().cloned()),
        None if remote => argv.push("/bin/sh".into()),
        None => argv.push(std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())),
    }
    if !remote && argv.first().is_some_and(|program| runnable(program, &env)) {
        argv = scrub_holder_env(&env, argv);
    }
    let mut run = serde_json::Map::new();
    run.insert("argv".into(), serde_json::json!(argv));
    run.insert("cwd".into(), serde_json::json!(params.cwd));
    run.insert("env".into(), serde_json::json!(env));
    run.insert(
        "size".into(),
        serde_json::json!({"cols": params.cols, "rows": params.rows}),
    );
    let palette = shared
        .scheme
        .locked("terminal scheme lock")
        .ok()
        .and_then(|palette| *palette);
    run.insert(
        "display".into(),
        palette.map_or_else(herdr::display, |palette| palette.display()),
    );
    if let Some(labels) = labels {
        run.insert("labels".into(), labels.clone());
    }
    Value::Object(run)
}

pub(super) async fn run(
    conn: &herdr::Conn,
    shared: &Shared,
    params: &SpawnParams,
    number: u64,
    labels: Option<&Value>,
) -> Result<Value, Error> {
    check_program(params)?;
    let mut request = run_params(shared, params, number, labels);
    identity::mark(&mut request);
    match conn.call("terminal.run", request).await {
        Ok(ran) => Ok(ran),
        Err(herdr::Error::Rpc(err)) if err.kind == "spawn_failed" => {
            Err(invalid(format!("cannot run the program: {}", err.message)))
        }
        Err(err) => Err(Error::core(&err)),
    }
}

pub async fn record_core(conn: &herdr::Conn, session: &str) {
    let (Ok(registry), Some(server)) =
        (rpc::helper::Registry::shared(), core_server_pid(conn).await)
    else {
        return;
    };
    let user = std::process::id();
    drop(registry.start(&format!("herdr-core-{session}"), user, || Ok(server)));
}

async fn core_server_pid(conn: &herdr::Conn) -> Option<u32> {
    fn pid_of(value: &serde_json::Value) -> Option<u32> {
        match value {
            serde_json::Value::Object(map) => map
                .get("pid")
                .and_then(serde_json::Value::as_u64)
                .and_then(|pid| u32::try_from(pid).ok())
                .or_else(|| map.values().find_map(pid_of)),
            _ => None,
        }
    }
    let status = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        conn.call("server.status", serde_json::json!({})),
    )
    .await
    .ok()?
    .ok()?;
    pid_of(&status)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    fn frame(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut v = channel.to_le_bytes().to_vec();
        v.push(kind);
        v.extend((payload.len() as u32).to_le_bytes());
        v.extend(payload);
        v
    }

    pub(crate) async fn fake_core(frames: Vec<Vec<u8>>, close: Value) -> herdr::Conn {
        let (mac_r, mut core_w) = duplex(1 << 20);
        let (core_r, mac_w) = duplex(1 << 20);
        tokio::spawn(async move {
            let mut r = tokio::io::BufReader::new(core_r);
            let mut line = String::new();
            tokio::io::AsyncBufReadExt::read_line(&mut r, &mut line)
                .await
                .unwrap();
            let hello = r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
            core_w
                .write_all(format!("{hello}\n").as_bytes())
                .await
                .unwrap();
            loop {
                let mut h = [0u8; 9];
                if r.read_exact(&mut h).await.is_err() {
                    return;
                }
                let mut p = vec![0u8; u32::from_le_bytes([h[5], h[6], h[7], h[8]]) as usize];
                r.read_exact(&mut p).await.unwrap();
                if h[4] != 0 {
                    continue;
                }
                let msg: Value = serde_json::from_slice(&p).unwrap();
                let result = match msg["method"].as_str() {
                    Some("terminal.get") => json!({"state":"finished","exit_code":3}),
                    _ => json!({"channel":5}),
                };
                let reply = json!({"jsonrpc":"2.0","id":msg["id"],"result":result});
                let out = frame(0, 0, reply.to_string().as_bytes());
                core_w.write_all(&out).await.unwrap();
                if msg["method"] == "terminal.attach" {
                    for f in &frames {
                        core_w.write_all(&frame(5, 0, f)).await.unwrap();
                    }
                    core_w
                        .write_all(&frame(5, 2, close.to_string().as_bytes()))
                        .await
                        .unwrap();
                }
            }
        });
        herdr::Conn::over(mac_r, mac_w, Duration::from_secs(5))
            .await
            .unwrap()
    }

    struct Fed {
        terminals: Terminals,
        screen: Arc<Mutex<ScreenState>>,
        out: broadcast::Receiver<Chunk>,
        code: Option<i32>,
        conn: herdr::Conn,
        _dir: tempfile::TempDir,
    }

    async fn fed(frames: Vec<Vec<u8>>, close: Value) -> Fed {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let conn = fake_core(frames, close).await;
        let stream = conn.attach("t", 100, 30, 0).await.unwrap();
        let screen = Arc::new(Mutex::new(ScreenState::new(100, 30)));
        let (output, out) = broadcast::channel(1 << 16);
        let (shared, mirror) = (terminals.shared.clone(), screen.clone());
        let code = tokio::spawn(async move {
            let recorder = OnceLock::new();
            feed(
                &shared,
                1,
                slots::Slot::VACANT,
                stream,
                None,
                None,
                &recorder,
                &mirror,
                &output,
            )
            .await
            .unwrap()
        })
        .await
        .unwrap();
        Fed {
            terminals,
            screen,
            out,
            code,
            conn,
            _dir: dir,
        }
    }

    fn lines() -> Vec<u8> {
        (1..=5000)
            .flat_map(|n| format!("line {n:06} αβγ→🙂 xxxx\r\n").into_bytes())
            .collect()
    }

    #[tokio::test]
    async fn mc10_attach_stream_gives_same_read_search_screen() {
        let bytes = lines();
        let frames = bytes.chunks(16384).map(<[u8]>::to_vec).collect();
        let got = fed(frames, json!({"exit_code":0})).await;
        let state = got.screen.lock().unwrap();
        assert_eq!(state.after, bytes.len() as u64);
        let kept = {
            let log = state.log.lock().unwrap();
            log.raw(log.start()).unwrap()
        };
        assert_eq!(kept, bytes[bytes.len() - kept.len()..]);
        let direct = Mutex::new(ScreenState::new(100, 30));
        let (output, _keep) = broadcast::channel(1 << 16);
        for chunk in bytes.chunks(READ_CHUNK) {
            stream::publish(
                &got.terminals.shared,
                2,
                slots::Slot::VACANT,
                chunk,
                &OnceLock::new(),
                &direct,
                &output,
            )
            .unwrap();
        }
        let direct = direct.lock().unwrap();
        let window = |s: &ScreenState| {
            let log = s.log.lock().unwrap();
            log.from(log.start()).unwrap()
        };
        let (a, b) = (window(&state), window(&direct));
        assert_eq!(output::read(&a, 16384).text, output::read(&b, 16384).text);
        assert_eq!(
            output::search(&a, "line 004321", 16384).unwrap().matches,
            output::search(&b, "line 004321", 16384).unwrap().matches
        );
        let last = |s: &ScreenState| match &s.parser {
            ScreenParser::Active(p) => p.contents(),
            _ => String::new(),
        };
        assert!(last(&state).contains("line 005000 αβγ→🙂"));
        assert_eq!(last(&state), last(&direct));
        assert_eq!(got.code, Some(0));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn te9163b_a_flood_terminal_yields_its_worker_between_frames() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let frames = vec![vec![b'x'; 4096]; 200];
        let conn = fake_core(frames, json!({})).await;
        let stream = conn.attach("t", 100, 30, 0).await.unwrap();
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        let screen = Arc::new(Mutex::new(ScreenState::new(100, 30)));
        let (output, out) = broadcast::channel(1 << 16);
        let shared = terminals.shared.clone();
        let feeding = tokio::spawn(async move {
            let recorder = OnceLock::new();
            feed(
                &shared,
                1,
                slots::Slot::VACANT,
                stream,
                None,
                None,
                &recorder,
                &screen,
                &output,
            )
            .await
            .unwrap()
        });
        let echo = tokio::spawn(async move { out.len() });
        let published = echo.await.unwrap();
        feeding.await.unwrap();
        assert!(
            published <= 2,
            "{published} chunks were published before another task ran"
        );
    }

    #[tokio::test]
    async fn mc10_split_utf8_frame_decodes_once() {
        let text = "a🙂b".as_bytes();
        let frames = vec![text[..2].to_vec(), text[2..4].to_vec(), text[4..].to_vec()];
        let mut got = fed(frames, json!({})).await;
        let mut announced = 0;
        while let Ok(chunk) = got.out.try_recv() {
            announced += chunk.len as usize;
        }
        assert_eq!(announced, text.len());
        let state = got.screen.lock().unwrap();
        assert_eq!(state.log.lock().unwrap().raw(0).unwrap(), text);
        let ScreenParser::Active(parser) = &state.parser else {
            panic!("no parser");
        };
        assert!(parser.contents().starts_with("a🙂b"));
    }

    #[tokio::test]
    async fn mc10_osc_7501_report_reaches_status() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let mut changes = terminals.subscribe_status();
        let conn = fake_core(vec![b"\x1b]7501;state=working\x07".to_vec()], json!({})).await;
        let stream = conn.attach("t", 100, 30, 0).await.unwrap();
        let screen = Mutex::new(ScreenState::new(100, 30));
        let (output, _keep) = broadcast::channel(16);
        let shared = terminals.shared.clone();
        let recorder = OnceLock::new();
        feed(
            &shared,
            7,
            slots::Slot::VACANT,
            stream,
            None,
            None,
            &recorder,
            &screen,
            &output,
        )
        .await
        .unwrap();
        let change = changes.try_recv().unwrap();
        assert_eq!(change.terminal, "7");
        assert!(!change.records.is_empty());
    }

    #[tokio::test]
    async fn mc10_exit_code_reaches_terminals() {
        let got = fed(vec![b"bye\r\n".to_vec()], json!({"reason":"exited"})).await;
        assert_eq!(got.code, None);
        let code = finished_code(&got.conn, "t", Duration::from_millis(20)).await;
        assert_eq!(code, Some(3));
        let named = fed(vec![], json!({"exit_code":7})).await;
        assert_eq!(named.code, Some(7));
    }

    async fn run_core(reply: Value) -> (herdr::Conn, tokio::sync::mpsc::UnboundedReceiver<Value>) {
        let (mac_r, mut core_w) = duplex(1 << 20);
        let (core_r, mac_w) = duplex(1 << 20);
        let (seen, got) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut r = tokio::io::BufReader::new(core_r);
            let mut line = String::new();
            tokio::io::AsyncBufReadExt::read_line(&mut r, &mut line)
                .await
                .unwrap();
            let hello = r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
            core_w
                .write_all(format!("{hello}\n").as_bytes())
                .await
                .unwrap();
            loop {
                let mut h = [0u8; 9];
                if r.read_exact(&mut h).await.is_err() {
                    return;
                }
                let mut p = vec![0u8; u32::from_le_bytes([h[5], h[6], h[7], h[8]]) as usize];
                r.read_exact(&mut p).await.unwrap();
                let msg: Value = serde_json::from_slice(&p).unwrap();
                let key = if reply.get("code").is_some() {
                    "error"
                } else {
                    "result"
                };
                let body = json!({"jsonrpc":"2.0","id":msg["id"],key:reply});
                core_w
                    .write_all(&frame(0, 0, body.to_string().as_bytes()))
                    .await
                    .unwrap();
                let _ = seen.send(msg);
            }
        });
        let conn = herdr::Conn::over(mac_r, mac_w, Duration::from_secs(5))
            .await
            .unwrap();
        (conn, got)
    }

    fn launch() -> SpawnParams {
        SpawnParams {
            cwd: "/work".into(),
            command: Some(vec!["claude".into(), "--flag".into()]),
            env: [
                ("ROUNDUP_AGENT".to_owned(), "7".to_owned()),
                ("CLAUDECODE".to_owned(), "1".to_owned()),
            ]
            .into(),
            unset: vec!["CLAUDE_CODE_SESSION_ID".into()],
            cols: 100,
            rows: 30,
            machine: None,
        }
    }

    #[tokio::test]
    async fn mc12_local_terminal_starts_through_herdr_core() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open_with(dir.path(), Bus::new(), &["CLAUDECODE"]).unwrap();
        let (conn, mut seen) = run_core(json!({"state":"live"})).await;
        run(&conn, &terminals.shared, &launch(), 4, None)
            .await
            .unwrap();
        let call = seen.recv().await.unwrap();
        assert_eq!(call["method"], "terminal.run");
        let p = &call["params"];
        assert_eq!(p["cwd"], "/work");
        assert!(p.get("name").is_none(), "a name collides across Daemons");
        assert_eq!(p["size"], json!({"cols":100,"rows":30}));
        assert_eq!(p["env"]["ROUNDUP_AGENT"], "7");
        assert_eq!(p["env"]["ROUNDUP_TERMINAL"], "4");
        assert_eq!(p["env"]["TERM"], "xterm-256color");
        let argv: Vec<&str> = p["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(&argv[argv.len() - 2..], ["claude", "--flag"]);
    }

    #[test]
    fn mc52_spawn_labelled_names_its_agent_in_the_core_list() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open_with(dir.path(), Bus::new(), &["CLAUDECODE"]).unwrap();
        let labels = crate::reconcile::labels("p", "a", "1", None);
        let p = run_params(&terminals.shared, &launch(), 4, Some(&labels));
        assert_eq!(p["labels"], labels);
        assert!(
            run_params(&terminals.shared, &launch(), 4, None)
                .get("labels")
                .is_none()
        );
    }

    #[tokio::test]
    async fn x17_a_program_runs_under_the_scheme_colours() {
        use contracts::terminal::Scheme;
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open_with(dir.path(), Bus::new(), &[]).unwrap();
        terminals
            .set_scheme(SchemeParams {
                scheme: Scheme::Light,
                background: "#ffffff".into(),
                foreground: "#4d4d4c".into(),
            })
            .await
            .unwrap();
        let p = run_params(&terminals.shared, &launch(), 4, None);
        assert_eq!(
            p["display"],
            json!({"cell": [0, 0], "bg": "#ffffff", "fg": "#4d4d4c"})
        );
    }

    #[tokio::test]
    async fn mc16_agent_env_has_no_session_leak() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open_with(dir.path(), Bus::new(), &["CLAUDECODE"]).unwrap();
        let p = run_params(&terminals.shared, &launch(), 4, None);
        assert!(p["env"].get("CLAUDECODE").is_none());
        for name in [
            "CLAUDECODE",
            "CLAUDE_CODE_SESSION_ID",
            "TMUX",
            "TERM_PROGRAM",
        ] {
            assert!(p["env"].get(name).is_none(), "{name}");
        }
        assert_eq!(p["env"]["ROUNDUP_AGENT"], "7");
    }

    #[test]
    fn mc16_core_starts_from_clean_environment() {
        let vars = [("PATH".to_owned(), "/usr/bin".to_owned())].into();
        let argv = core_command("/bin/herdr-core", &vars, "roundup");
        assert_eq!(argv[..3], ["env", "-i", "PATH=/usr/bin"]);
    }

    #[test]
    fn mc51_connect_names_the_roundup_session() {
        let argv = core_command("/bin/herdr-core", &BTreeMap::new(), "roundup");
        assert_eq!(
            argv[2..],
            ["/bin/herdr-core", "connect", "--session", "roundup"]
        );
    }

    #[tokio::test]
    async fn mc59_missing_test_core_fails_loud_without_path_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        terminals.core_bin = None;
        let err = terminals.core().await.err().unwrap();
        assert!(err.to_string().starts_with("test_core_missing"), "{err}");
    }

    #[tokio::test]
    async fn mc16_spawn_failed_is_the_callers_error() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let (conn, _seen) = run_core(
            json!({"code":-32000,"message":"no such directory","data":{"kind":"spawn_failed"}}),
        )
        .await;
        let err = run(&conn, &terminals.shared, &launch(), 1, None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cannot run"), "{err}");
    }
}
