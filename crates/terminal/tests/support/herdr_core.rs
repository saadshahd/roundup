#![allow(clippy::print_stderr)]
use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde_json::{Value, json};

fn spawn_thread(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().spawn(work);
}

const DATA: u8 = 0;
const CREDIT: u8 = 1;
const CLOSE: u8 = 2;
const RESIZE: u8 = 3;
const FACTS: u8 = 5;

const CREDIT_WINDOW: i64 = 64 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn frame(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = channel.to_le_bytes().to_vec();
    v.push(kind);
    v.extend((payload.len() as u32).to_le_bytes());
    v.extend(payload);
    v
}

fn failure(kind: &str, hint: &str, message: String) -> Value {
    json!({"code":-32000,"data":{"hint":hint,"kind":kind},"message":message})
}

#[derive(Clone)]
struct Exit {
    code: Option<u32>,
    reason: &'static str,
}

impl Exit {
    fn reason_object(&self) -> Value {
        json!({"exit_code":self.code,"reason":self.reason,"signal":null})
    }
}

#[derive(Default)]
struct Live {
    output: Vec<u8>,
    channels: Vec<(Arc<Core>, u32)>,
    exit: Option<Exit>,
}

struct Terminal {
    id: String,
    pid: Option<u32>,
    cwd: String,
    argv: Vec<String>,
    labels: Value,
    live: Mutex<Live>,
    cell: (u64, u64),
    colours: Mutex<[Option<String>; 2]>,
    ghostty: String,
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Mutex<std::sync::mpsc::Sender<Vec<u8>>>,
}

#[derive(Default)]
struct Store {
    terminals: Mutex<HashMap<String, Arc<Terminal>>>,
    next_terminal: AtomicU32,
    kept: bool,
    stopped: AtomicBool,
    silent: std::path::PathBuf,
}

impl Store {
    fn stay_silent(&self) {
        while self.silent.exists() {
            pause(20);
        }
    }

    fn reap(&self) {
        for t in lock(&self.terminals).values() {
            if let Some(pid) = t.pid.and_then(|pid| i32::try_from(pid).ok()) {
                let pid = nix::unistd::Pid::from_raw(pid);
                let _ = nix::sys::signal::killpg(pid, nix::sys::signal::SIGKILL);
                let _ = nix::sys::signal::kill(pid, nix::sys::signal::SIGKILL);
            }
        }
    }
}

struct Core {
    out: Mutex<Box<dyn Write + Send>>,
    store: Arc<Store>,
    attached: Mutex<HashMap<u32, Arc<Terminal>>>,
    next_channel: AtomicU32,
    credit: Mutex<HashMap<u32, i64>>,
    credit_back: Condvar,
    gone: AtomicBool,
    backlog_mark: Option<(std::path::PathBuf, AtomicI64)>,
}

impl Core {
    fn await_credit(&self, channel: u32) {
        let mut credit = lock(&self.credit);
        while self.starved_in(&credit, channel) {
            credit = self
                .credit_back
                .wait(credit)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn starved_in(&self, credit: &HashMap<u32, i64>, channel: u32) -> bool {
        !self.gone.load(Ordering::Relaxed) && credit.get(&channel).is_some_and(|c| *c <= 0)
    }

    fn starved(&self, channel: u32) -> bool {
        self.starved_in(&lock(&self.credit), channel)
    }

    fn spend(&self, channel: u32, len: usize) {
        if let Some(c) = lock(&self.credit).get_mut(&channel) {
            *c -= i64::try_from(len).unwrap_or(i64::MAX);
            if let Some((path, mark)) = &self.backlog_mark {
                let held = CREDIT_WINDOW - *c;
                if held > mark.fetch_max(held, Ordering::Relaxed) {
                    let _ = std::fs::write(path, held.to_string());
                }
            }
        }
    }

    fn end(&self) {
        self.gone.store(true, Ordering::Relaxed);
        let _held = lock(&self.credit);
        self.credit_back.notify_all();
    }

    fn stop(&self) {
        self.store.reap();
        if self.store.kept {
            self.store.stopped.store(true, Ordering::Relaxed);
        } else {
            std::process::exit(0);
        }
    }

    fn send(&self, bytes: &[u8]) {
        let mut out = lock(&self.out);
        let _ = out.write_all(bytes).and_then(|()| out.flush());
    }

    fn reply(&self, id: &Value, result: Result<Value, Value>) {
        let body = match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error}),
        };
        self.send(&frame(0, DATA, body.to_string().as_bytes()));
    }

    fn run(self: &Arc<Self>, params: &Value) -> Result<Value, Value> {
        let bad = |what: &str| failure("invalid_params", "see terminal.run", what.to_owned());
        if std::env::var_os("TMPDIR").is_some_and(|tmp| {
            std::path::Path::new(&tmp)
                .join("herdr-core-refuse-saves")
                .exists()
        }) {
            return Err(failure(
                "core_error",
                "restart the core",
                "cannot save terminals: registry writer stopped".to_owned(),
            ));
        }
        let argv: Vec<String> = params
            .get("argv")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .filter(|a: &Vec<String>| !a.is_empty())
            .ok_or_else(|| bad("argv must be a non-empty array"))?;
        let cwd = params
            .get("cwd")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("cwd must be a string"))?;
        let size = |key: &str, default: u16| {
            params
                .get("size")
                .and_then(|s| s.get(key))
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(default)
        };
        let spawn_failed = |why: String| {
            failure(
                "spawn_failed",
                "check the program name and cwd",
                format!(
                    "cannot start {:?}: {}",
                    argv.first(),
                    why.lines()
                        .next()
                        .unwrap_or_default()
                        .split(" because")
                        .next()
                        .unwrap_or_default()
                ),
            )
        };
        if !std::path::Path::new(cwd).is_dir() {
            return Err(spawn_failed(
                "No such file or directory (os error 2)".into(),
            ));
        }
        let id = format!(
            "t{}",
            self.store.next_terminal.fetch_add(1, Ordering::Relaxed) + 1
        );
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: size("rows", 24),
                cols: size("cols", 80),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| spawn_failed(e.to_string()))?;
        let mut command = CommandBuilder::from_argv(argv.iter().map(Into::into).collect());
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        if let Some(env) = params.get("env").and_then(Value::as_object) {
            for (name, value) in env.iter().filter(|(name, _)| !name.starts_with("HC_")) {
                if let Some(value) = value.as_str() {
                    command.env(name, value);
                }
            }
        }
        command.env("HC_TERMINAL_ID", &id);
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| spawn_failed(e.to_string()))?;
        drop(pair.slave);
        let (mut reader, writer) = match (pair.master.try_clone_reader(), pair.master.take_writer())
        {
            (Ok(r), Ok(w)) => (r, w),
            (Err(e), _) | (_, Err(e)) => return Err(spawn_failed(e.to_string())),
        };
        let (input, queued) = std::sync::mpsc::channel::<Vec<u8>>();
        spawn_thread(move || {
            let mut writer = writer;
            while let Ok(bytes) = queued.recv() {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    return;
                }
            }
        });
        let terminal = Arc::new(Terminal {
            id: id.clone(),
            pid: child.process_id(),
            cwd: cwd.to_owned(),
            argv,
            labels: params.get("labels").cloned().unwrap_or_else(|| json!({})),
            live: Mutex::default(),
            cell: cell_of(params),
            colours: Mutex::default(),
            ghostty: params
                .pointer("/env/TERM_PROGRAM_VERSION")
                .and_then(Value::as_str)
                .unwrap_or("1.3.2-dev")
                .to_owned(),
            master: Mutex::new(pair.master),
            input: Mutex::new(input),
        });
        take_colours(&terminal, params.get("display").unwrap_or(&Value::Null));
        lock(&self.store.terminals).insert(id, terminal.clone());
        let t = terminal.clone();
        let (done, drained) = std::sync::mpsc::channel::<()>();
        spawn_thread(move || {
            let mut buf = [0u8; 8192];
            loop {
                let viewers = lock(&t.live).channels.clone();
                for (core, channel) in &viewers {
                    core.await_credit(*channel);
                }
                let Ok(n @ 1..) = reader.read(&mut buf) else {
                    break;
                };
                let read = buf.get(..n).unwrap_or_default();
                answer_pixel_queries(&t, read);
                let chunk = answer_colour_queries(&t, read);
                if chunk.is_empty() {
                    continue;
                }
                let mut live = lock(&t.live);
                live.output.extend_from_slice(&chunk);
                for (core, channel) in &live.channels {
                    core.spend(*channel, chunk.len());
                    core.send(&frame(*channel, DATA, &chunk));
                }
            }
            let _ = done.send(());
        });
        let t = terminal.clone();
        spawn_thread(move || {
            let status = child.wait();
            let ended_by_signal = status.as_ref().is_ok_and(|s| s.signal().is_some());
            loop {
                let held = lock(&t.live)
                    .channels
                    .iter()
                    .any(|(core, channel)| core.starved(*channel));
                if held && ended_by_signal {
                    break;
                }
                let waited = drained.recv_timeout(std::time::Duration::from_millis(200));
                if !(held && matches!(waited, Err(std::sync::mpsc::RecvTimeoutError::Timeout))) {
                    break;
                }
            }
            let exit = match status {
                Ok(status) if status.signal().is_none() => Exit {
                    code: Some(status.exit_code()),
                    reason: "exited",
                },
                _ => Exit {
                    code: None,
                    reason: "killed",
                },
            };
            let mut live = lock(&t.live);
            for (core, channel) in live.channels.drain(..) {
                core.send(&frame(
                    channel,
                    CLOSE,
                    exit.reason_object().to_string().as_bytes(),
                ));
            }
            live.exit = Some(exit);
        });
        Ok(self.describe(&terminal))
    }

    fn describe(&self, t: &Terminal) -> Value {
        let live = lock(&t.live);
        let output = String::from_utf8_lossy(&live.output);
        let title = output.rsplit_once("\x1b]0;").map(|(_, title)| title);
        let title = title.and_then(|title| title.split('\x07').next());
        let exit = live.exit.clone();
        json!({
            "address": t.id,
            "state": if exit.is_some() { "finished" } else { "live" },
            "pid": t.pid,
            "cwd": t.cwd,
            "argv": t.argv,
            "exit_code": exit.as_ref().and_then(|e| e.code),
            "reason": exit.as_ref().map(|e| e.reason),
            "signal": null,
            "title": title.unwrap_or_default(),
            "labels": t.labels,
        })
    }

    fn list(&self, params: &Value) -> Value {
        let want = params.get("labels").and_then(Value::as_object);
        let all = params.get("all").and_then(Value::as_bool).unwrap_or(false);
        let mut found: Vec<Arc<Terminal>> = lock(&self.store.terminals)
            .values()
            .filter(|t| all || lock(&t.live).exit.is_none())
            .filter(|t| {
                want.is_none_or(|want| want.iter().all(|(k, v)| t.labels.get(k) == Some(v)))
            })
            .cloned()
            .collect();
        found.sort_by_key(|t| t.id.clone());
        json!({"terminals": found.iter().map(|t| self.describe(t)).collect::<Vec<_>>()})
    }

    fn terminal(&self, params: &Value) -> Result<Arc<Terminal>, Value> {
        let id = params
            .get("terminal")
            .and_then(Value::as_str)
            .unwrap_or_default();
        lock(&self.store.terminals).get(id).cloned().ok_or_else(|| {
            failure(
                "not_found",
                "see `hc ls --all`",
                format!("no terminal {id}"),
            )
        })
    }

    fn attach(self: &Arc<Self>, id: &Value, params: &Value) -> Result<(), Value> {
        let t = self.terminal(params)?;
        let mut live = lock(&t.live);
        if live.exit.is_some() {
            return Err(failure(
                "finished",
                &format!("read what it left: hc read {}", t.id),
                format!("{} has finished", t.id),
            ));
        }
        let display = params.get("display").unwrap_or(&Value::Null);
        record_display(display);
        take_colours(&t, display);
        if let (Some(cols), Some(rows)) = (
            params.get("cols").and_then(Value::as_u64),
            params.get("rows").and_then(Value::as_u64),
        ) {
            resize(&t, cols, rows);
        }
        let channel = self.next_channel.fetch_add(1, Ordering::Relaxed);
        lock(&self.attached).insert(channel, t.clone());
        self.reply(id, Ok(json!({"channel":channel})));
        lock(&self.credit).insert(
            channel,
            CREDIT_WINDOW - i64::try_from(live.output.len()).unwrap_or(i64::MAX),
        );
        if !live.output.is_empty() {
            self.send(&frame(channel, DATA, &live.output));
        }
        live.channels.push((self.clone(), channel));
        Ok(())
    }

    fn call(self: &Arc<Self>, msg: &Value) {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        eprintln!("call {msg}");
        let result = match msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "terminal.run" => self.run(&params),
            "terminal.get" => self.terminal(&params).map(|t| self.describe(&t)),
            "terminal.read" => self.terminal(&params).map(|t| {
                let text = String::from_utf8_lossy(&lock(&t.live).output).replace("\r\n", "\n");
                json!({"text": text, "complete": true, "how": "screen", "why": null})
            }),
            "terminal.kill" => self.terminal(&params).and_then(|t| {
                let pid = t
                    .pid
                    .and_then(|pid| i32::try_from(pid).ok())
                    .ok_or_else(|| {
                        failure(
                            "not_found",
                            "the terminal has no process",
                            "no process".into(),
                        )
                    })?;
                match nix::sys::signal::kill(
                    nix::unistd::Pid::from_raw(pid),
                    nix::sys::signal::SIGKILL,
                ) {
                    Ok(()) | Err(nix::errno::Errno::ESRCH) => {}
                    Err(e) => return Err(failure("not_found", "already gone", e.to_string())),
                }
                for _ in 0..250 {
                    if lock(&t.live).exit.is_some() {
                        break;
                    }
                    pause(20);
                }
                Ok(json!({}))
            }),
            "terminal.list" => Ok(self.list(&params)),
            "machine.exec" => {
                let this = Arc::clone(self);
                spawn_thread(move || this.reply(&id, exec(&params)));
                return;
            }
            "machine.list" => Ok(json!({"machines": std::env::var("ROUNDUP_TEST_MACHINES")
                .unwrap_or_default()
                .split(',')
                .filter(|name| !name.is_empty())
                .map(|name| json!({"name": name, "state": "ready"}))
                .collect::<Vec<_>>()})),
            "terminal.rm" => self.terminal(&params).and_then(|t| {
                if lock(&t.live).exit.is_none() {
                    return Err(failure(
                        "live",
                        "end its program first",
                        format!("terminal {} is live", t.id),
                    ));
                }
                lock(&self.store.terminals).remove(&t.id);
                Ok(json!({"removed": t.id}))
            }),
            "server.stop" => {
                self.reply(&id, Ok(json!({"stopped": true})));
                return self.stop();
            }
            "terminal.attach" => {
                if let Err(error) = self.attach(&id, &params) {
                    self.reply(&id, Err(error));
                }
                return;
            }
            other => Err(failure(
                "unknown_method",
                "the test-support core speaks hello, terminal.run, terminal.get, terminal.attach",
                format!("no method {other}"),
            )),
        };
        self.reply(&id, result);
    }

    fn on_channel(&self, channel: u32, kind: u8, payload: &[u8]) {
        let Some(t) = lock(&self.attached).get(&channel).cloned() else {
            return;
        };
        match (kind, payload) {
            (DATA, bytes) => {
                let _ = lock(&t.input).send(bytes.to_vec());
            }
            (FACTS, display) => {
                if let Ok(display) = serde_json::from_slice::<Value>(display) {
                    record_display(&display);
                    take_colours(&t, &display);
                }
            }
            (CREDIT, [b0, b1, b2, b3]) => {
                if let Some(c) = lock(&self.credit).get_mut(&channel) {
                    *c += i64::from(u32::from_le_bytes([*b0, *b1, *b2, *b3]));
                }
                self.credit_back.notify_all();
            }
            (RESIZE, [c0, c1, r0, r1]) => resize(
                &t,
                u16::from_le_bytes([*c0, *c1]).into(),
                u16::from_le_bytes([*r0, *r1]).into(),
            ),
            (CLOSE, _) => {
                lock(&t.live)
                    .channels
                    .retain(|(core, c)| !(std::ptr::eq(Arc::as_ptr(core), self) && *c == channel));
                lock(&self.attached).remove(&channel);
                lock(&self.credit).remove(&channel);
                self.credit_back.notify_all();
            }
            _ => {}
        }
    }
}

fn record_display(display: &Value) {
    let Some(tmp) = std::env::var_os("TMPDIR") else {
        return;
    };
    let line = format!("{display}\n");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::path::Path::new(&tmp).join("herdr-core-displays"))
    {
        let _ = file.write_all(line.as_bytes());
    }
}

fn cell_of(params: &Value) -> (u64, u64) {
    let cell = params.get("display").and_then(|d| d.get("cell"));
    let at = |i: usize| cell.and_then(|c| c.get(i)).and_then(Value::as_u64);
    match (at(0), at(1)) {
        (Some(w), Some(h)) => (w, h),
        _ => (10, 20),
    }
}

fn answer_pixel_queries(t: &Terminal, chunk: &[u8]) {
    let (w, h) = t.cell;
    let (cols, rows) = lock(&t.master)
        .get_size()
        .map_or((0, 0), |s| (u64::from(s.cols), u64::from(s.rows)));
    let text = String::from_utf8_lossy(chunk);
    if text.contains("\x1b[>q") {
        let _ = lock(&t.input).send(format!("\x1bP>|ghostty {}\x1b\\", t.ghostty).into_bytes());
    }
    for query in text.matches("\x1b[14t").chain(text.matches("\x1b[16t")) {
        let reply = match query {
            "\x1b[14t" => format!("\x1b[4;{};{}t", rows * h, cols * w),
            _ => format!("\x1b[6;{h};{w}t"),
        };
        let _ = lock(&t.input).send(reply.into_bytes());
    }
}

fn take_colours(t: &Terminal, display: &Value) {
    let mut colours = lock(&t.colours);
    for (slot, key) in colours.iter_mut().zip(["fg", "bg"]) {
        if let Some(colour) = display.get(key).and_then(Value::as_str) {
            *slot = Some(colour.to_owned());
        }
    }
}

fn answer_colour_queries(t: &Terminal, chunk: &[u8]) -> Vec<u8> {
    let colours = lock(&t.colours).clone();
    let queries = [(10, &colours[0]), (11, &colours[1])]
        .into_iter()
        .filter_map(|(code, colour)| Some((format!("\x1b]{code};?\x1b\\"), code, colour.clone()?)))
        .collect::<Vec<_>>();
    let mut kept = Vec::with_capacity(chunk.len());
    let mut rest = chunk;
    while !rest.is_empty() {
        let found = queries
            .iter()
            .find(|(query, ..)| rest.starts_with(query.as_bytes()));
        match found {
            Some((query, code, colour)) => {
                let hex = |i: usize| colour.get(i..i + 2).unwrap_or("00").to_owned();
                let (r, g, b) = (hex(1), hex(3), hex(5));
                let reply = format!("\x1b]{code};rgb:{r}{r}/{g}{g}/{b}{b}\x1b\\");
                let _ = lock(&t.input).send(reply.into_bytes());
                rest = rest.get(query.len()..).unwrap_or_default();
            }
            None => {
                kept.extend_from_slice(rest.get(..1).unwrap_or_default());
                rest = rest.get(1..).unwrap_or_default();
            }
        }
    }
    kept
}

fn resize(t: &Terminal, cols: u64, rows: u64) {
    let (Ok(cols), Ok(rows)) = (u16::try_from(cols), u16::try_from(rows)) else {
        return;
    };
    let _ = lock(&t.master).resize(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    });
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("connect") => {
            let session = session()?;
            let tmp = std::env::var_os("TMPDIR").map(std::path::PathBuf::from);
            match tmp.filter(|t| t.join("herdr-core-persist").exists()) {
                Some(tmp) => proxy(&tmp, &session),
                None => {
                    let core = new_core(Box::new(io::stdout()), Arc::default());
                    let ended = serve(&core, &mut io::stdin().lock());
                    core.end();
                    core.store.reap();
                    ended
                }
            }
        }
        Some("server") if args.next().as_deref() == Some("stop") => {
            let session = std::env::var_os("HC_SESSION").unwrap_or_default();
            let home = std::env::var_os("HOME").unwrap_or_default();
            let pid = std::path::Path::new(&home)
                .join(".local/state/herdr-core")
                .join(session)
                .join("herdr-core.pid");
            if let Ok(pid) = std::fs::read_to_string(&pid) {
                let _ = std::process::Command::new("kill").arg(pid.trim()).status();
            }
            Ok(())
        }
        Some("serve") => {
            let tmp = std::path::PathBuf::from(args.next().unwrap_or_default());
            listen(&tmp)
        }
        _ => {
            eprintln!("usage: herdr-core-test connect");
            std::process::exit(2);
        }
    }
}

type Client = (Arc<Store>, std::os::unix::net::UnixStream);

fn session() -> io::Result<String> {
    let session = std::env::args().skip_while(|arg| arg != "--session").nth(1);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let (Some(session), Some(home)) = (&session, home) {
        std::fs::create_dir_all(home.join(".local/state/herdr-core").join(session))?;
    }
    Ok(session
        .filter(|session| !session.contains("-test-"))
        .unwrap_or_else(|| "shared".to_owned()))
}

fn backlog_mark() -> Option<(std::path::PathBuf, AtomicI64)> {
    let test = std::os::unix::process::parent_id();
    let path = std::path::Path::new("/tmp").join(format!("herdr-core-backlog-{test}"));
    path.exists().then_some((path, AtomicI64::new(0)))
}

fn new_core(out: Box<dyn Write + Send>, store: Arc<Store>) -> Arc<Core> {
    Arc::new(Core {
        backlog_mark: backlog_mark(),
        out: Mutex::new(out),
        store,
        attached: Mutex::default(),
        next_channel: AtomicU32::new(1),
        credit: Mutex::default(),
        credit_back: Condvar::new(),
        gone: AtomicBool::new(false),
    })
}

struct Queued(std::sync::mpsc::Sender<Vec<u8>>);

impl Queued {
    fn new(mut out: impl Write + Send + 'static) -> Self {
        let (tx, queued) = std::sync::mpsc::channel::<Vec<u8>>();
        spawn_thread(move || {
            while let Ok(bytes) = queued.recv() {
                if out.write_all(&bytes).and_then(|()| out.flush()).is_err() {
                    return;
                }
            }
        });
        Self(tx)
    }
}

impl Write for Queued {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .send(bytes.to_vec())
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn exec(params: &Value) -> Result<Value, Value> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use std::os::unix::process::ExitStatusExt;
    let spawn_failed = |why: String| failure("spawn_failed", "", why);
    let argv: Vec<String> = params
        .get("argv")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| failure("invalid_params", "", "no argv".into()))?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).stdin(std::process::Stdio::null());
    if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
        if !std::path::Path::new(cwd).is_dir() {
            return Err(spawn_failed(format!("cannot start folder {cwd}")));
        }
        cmd.current_dir(cwd);
    }
    let out = cmd
        .output()
        .map_err(|e| spawn_failed(format!("cannot start {program}: {e}")))?;
    Ok(json!({
        "code": out.status.code(),
        "signal": out.status.signal(),
        "stdout": STANDARD.encode(&out.stdout),
        "stderr": STANDARD.encode(&out.stderr),
        "truncated": false,
        "timed_out": false,
        "ms": 0,
    }))
}

fn pause(ms: u64) {
    let (_keep, never) = std::sync::mpsc::channel::<()>();
    let _ = never.recv_timeout(std::time::Duration::from_millis(ms));
}

fn tmp_refuse(upgrade: &std::path::Path) -> std::path::PathBuf {
    upgrade.with_file_name("herdr-core-refuse-saves")
}

fn listen(tmp: &std::path::Path) -> io::Result<()> {
    let marker = tmp.join("herdr-core-persist");
    let upgrade = tmp.join("herdr-core-upgrade");
    let listener = std::os::unix::net::UnixListener::bind(tmp.join("herdr-core.sock"))?;
    std::fs::write(tmp.join("herdr-core.pid"), std::process::id().to_string())?;
    let stores: Arc<Mutex<HashMap<String, Arc<Store>>>> = Arc::default();
    let open: Arc<Mutex<HashMap<u64, Client>>> = Arc::default();
    let (watch, streams) = (stores.clone(), open.clone());
    spawn_thread(move || {
        while marker.exists() {
            let restarts = upgrade.exists();
            for (store, stream) in lock(&streams).values() {
                if restarts || store.stopped.load(Ordering::Relaxed) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
            if restarts {
                let _ = std::fs::remove_file(tmp_refuse(&upgrade));
                let _ = std::fs::remove_file(&upgrade);
            }
            lock(&watch).retain(|_, store| !store.stopped.load(Ordering::Relaxed));
            pause(20);
        }
        lock(&watch).values().for_each(|store| store.reap());
        std::process::exit(0);
    });
    for (n, stream) in (0u64..).zip(listener.incoming()) {
        let Ok(stream) = stream else { continue };
        let (Ok(writer), Ok(kept)) = (stream.try_clone(), stream.try_clone()) else {
            continue;
        };
        let (open, stores, kept_in) = (open.clone(), stores.clone(), tmp.to_path_buf());
        spawn_thread(move || {
            let mut input = io::BufReader::new(stream);
            let mut session = String::new();
            if input.read_line(&mut session).is_err() {
                return;
            }
            let silent = kept_in.join(format!("herdr-core-silent-{}", session.trim()));
            let kept_store = || {
                Arc::new(Store {
                    kept: true,
                    silent,
                    ..Store::default()
                })
            };
            let store = lock(&stores)
                .entry(session)
                .or_insert_with(kept_store)
                .clone();
            lock(&open).insert(n, (store.clone(), kept));
            let core = new_core(Box::new(Queued::new(writer)), store);
            let _ = serve(&core, &mut input);
            core.end();
            lock(&open).remove(&n);
            lock(&core.attached).clear();
            for t in lock(&core.store.terminals).values() {
                lock(&t.live)
                    .channels
                    .retain(|(c, _)| !Arc::ptr_eq(c, &core));
            }
        });
    }
    Ok(())
}

fn proxy(tmp: &std::path::Path, session: &str) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    let socket = tmp.join("herdr-core.sock");
    let starting = tmp.join("herdr-core-starting");
    let mut started = false;
    let stream = loop {
        if let Ok(stream) = std::os::unix::net::UnixStream::connect(&socket) {
            break stream;
        }
        if !started
            && std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&starting)
                .is_ok()
        {
            let _ = std::fs::remove_file(&socket);
            std::process::Command::new(std::env::current_exe()?)
                .arg("serve")
                .arg(tmp)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .process_group(0)
                .spawn()?;
            started = true;
        }
        pause(20);
    };
    if started {
        let _ = std::fs::remove_file(&starting);
    }
    let mut up = stream.try_clone()?;
    writeln!(up, "{session}")?;
    spawn_thread(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut up);
        let _ = up.shutdown(std::net::Shutdown::Both);
    });
    let mut down = stream;
    let mut out = io::stdout().lock();
    let mut buf = [0u8; 8192];
    while let Ok(n) = down.read(&mut buf) {
        if n == 0 || buf.get(..n).is_none_or(|b| out.write_all(b).is_err()) || out.flush().is_err()
        {
            break;
        }
    }
    Ok(())
}

fn serve(core: &Arc<Core>, input: &mut impl BufRead) -> io::Result<()> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    core.store.stay_silent();
    let hello: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
    let id = hello.get("id").cloned().unwrap_or(Value::Null);
    let wanted = hello
        .get("params")
        .and_then(|p| p.get("generation"))
        .and_then(Value::as_u64);
    let reply = if wanted == Some(1) {
        json!({"jsonrpc":"2.0","id":id,"result":{"generation":1,"version":"0.1.21-test","framed":true,
            "methods":["terminal.run","terminal.get","terminal.read","terminal.attach","terminal.kill","terminal.list","terminal.rm","server.stop","machine.list","machine.exec"]}})
    } else {
        let msg = format!(
            "protocol generation {} not supported",
            wanted.unwrap_or_default()
        );
        let error = failure(
            "unsupported_generation",
            "this core speaks generation 1",
            msg,
        );
        json!({"jsonrpc":"2.0","id":id,"error":error})
    };
    core.send(format!("{reply}\n").as_bytes());
    if wanted != Some(1) {
        return Ok(());
    }
    let mut header = [0u8; 9];
    while input.read_exact(&mut header).is_ok() {
        let [c0, c1, c2, c3, kind, l0, l1, l2, l3] = header;
        let mut payload = vec![0u8; u32::from_le_bytes([l0, l1, l2, l3]) as usize];
        input.read_exact(&mut payload)?;
        core.store.stay_silent();
        let channel = u32::from_le_bytes([c0, c1, c2, c3]);
        if channel != 0 {
            core.on_channel(channel, kind, &payload);
        } else if kind == DATA
            && let Ok(msg) = serde_json::from_slice::<Value>(&payload)
        {
            core.call(&msg);
        }
    }
    Ok(())
}
