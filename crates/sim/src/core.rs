//! A pretend herdr-core: it keeps Terminals while roundup comes and goes. No PTY: what runs in a Terminal is a player.

use crate::link::{Link, Packet};
use crate::stage::{Bytes, Lines, Stage};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::channel::{mpsc, oneshot};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Stdio;
use std::rc::{Rc, Weak};

const DATA: u8 = 0;
const CREDIT: u8 = 1;
const CLOSE: u8 = 2;
const WINDOW: i64 = 64 * 1024;

pub struct Terminal {
    id: String,
    pub pid: i32,
    cwd: String,
    argv: Value,
    labels: Value,
    pub output: RefCell<String>,
    pub exit: RefCell<Option<Value>>,
    channels: RefCell<Vec<Weak<Channel>>>,
    pub keys: Bytes,
    typed: RefCell<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
}

struct Channel {
    number: u32,
    out: Bytes,
    terminal: Rc<Terminal>,
    credit: Cell<i64>,
    unsent: RefCell<Vec<u8>>,
    closed: Cell<bool>,
}

fn frame(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = channel.to_le_bytes().to_vec();
    bytes.push(kind);
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(payload);
    bytes
}

impl Channel {
    fn send(&self, kind: u8, payload: &[u8]) {
        drop(self.out.unbounded_send(frame(self.number, kind, payload)));
    }

    /// Sends the output that the reader has room for, then the end.
    fn pump(&self) {
        let mut unsent = self.unsent.borrow_mut();
        while self.credit.get() > 0 && !unsent.is_empty() {
            let count = unsent.len().min(self.credit.get() as usize).min(8192);
            self.send(DATA, &unsent.drain(..count).collect::<Vec<_>>());
            self.credit.set(self.credit.get() - count as i64);
        }
        if let Some(exit) = &*self.terminal.exit.borrow()
            && unsent.is_empty()
            && !self.closed.replace(true)
        {
            self.send(CLOSE, exit.to_string().as_bytes());
        }
    }
}

const TITLE: &str = "\x1b]0;";
const STATE: &str = "\x1b]7501;";

/// What a viewer who comes late gets: herdr-core paints the screen as it is now, not how it came to be
/// (spikes/herdr-core-client/REPORT.md, Q4 and Q7). Of all titles only the last is there, and of the states that
/// programs tell in OSC 7501 the last of each `id` that nothing cleared (measured with herdr-core 0.1.21).
fn paint(output: &str) -> String {
    let mut parts = output.split("\x1b]");
    let mut text = parts.next().unwrap_or_default().to_owned();
    let mut title = String::new();
    let mut states = BTreeMap::new();
    for part in parts {
        let end = part.find(['\x07', '\x1b']).expect("an OSC ends");
        let after = &part[end..];
        let after = after.strip_prefix("\x1b\\").unwrap_or(after);
        text += after.strip_prefix('\x07').unwrap_or(after);
        match part[..end].split_once(';') {
            Some(("0", name)) => title = format!("{TITLE}{name}\x07"),
            Some(("7501", state)) => {
                let id = state.split(':').find_map(|field| field.strip_prefix("id="));
                match (state.starts_with("state=clear"), id) {
                    (true, None) => states.clear(),
                    (true, Some(id)) => drop(states.remove(id)),
                    (false, id) => {
                        let id = id.unwrap_or_default().to_owned();
                        states.insert(id, format!("{STATE}{state}\x1b\\"));
                    }
                }
            }
            _ => panic!("no pretend program writes {part:?}"),
        }
    }
    let states: String = states.into_values().collect();
    text + &title + &states
}

impl Terminal {
    pub fn print(&self, text: &str) {
        self.output.borrow_mut().push_str(text);
        for channel in self.viewers() {
            channel
                .unsent
                .borrow_mut()
                .extend_from_slice(text.as_bytes());
        }
        self.pump();
    }

    fn viewers(&self) -> Vec<Rc<Channel>> {
        self.channels
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect()
    }

    fn pump(&self) {
        self.viewers().iter().for_each(|channel| channel.pump());
    }

    /// What is typed into it. One program can take it.
    pub fn keys(&self) -> mpsc::UnboundedReceiver<Vec<u8>> {
        self.typed
            .borrow_mut()
            .take()
            .expect("one program reads a Terminal")
    }

    fn describe(&self) -> Value {
        let exit = self.exit.borrow();
        let of = |name: &str| exit.as_ref().map_or(Value::Null, |exit| exit[name].clone());
        json!({
            "address": self.id, "state": if exit.is_some() { "finished" } else { "live" }, "pid": self.pid,
            "cwd": self.cwd, "argv": self.argv, "exit_code": of("exit_code"), "reason": of("reason"), "signal": of("signal"),
            "labels": self.labels,
        })
    }
}

pub struct Core {
    stage: Rc<Stage>,
    terminals: RefCell<BTreeMap<String, Rc<Terminal>>>,
    started: Cell<u32>,
}

type Answer = Result<Value, Value>;

fn failure(kind: &str, message: String) -> Value {
    json!({"code": -32000, "data": {"hint": "", "kind": kind}, "message": message})
}

impl Core {
    pub fn new(stage: &Rc<Stage>) -> Rc<Self> {
        Rc::new(Self {
            stage: Rc::clone(stage),
            terminals: RefCell::default(),
            started: Cell::new(0),
        })
    }

    pub fn terminal(&self, id: &str) -> Option<Rc<Terminal>> {
        self.terminals.borrow().get(id).cloned()
    }

    /// Serves one `herdr-core connect`, until roundup lets go of it.
    pub async fn serve(self: Rc<Self>, link: Link, hello: Packet) {
        let session = hello.body["args"]
            .as_array()
            .and_then(|args| args.last()?.as_str())
            .unwrap_or("default")
            .to_owned();
        let home = self
            .stage
            .world
            .borrow()
            .root()
            .join("home/.local/state/herdr-core")
            .join(session);
        std::fs::create_dir_all(home).expect("the core's own folder");
        let mut fds = hello.fds.into_iter();
        let (Some(input), Some(output)) = (fds.next(), fds.next()) else {
            panic!("herdr-core connect without its pipes");
        };
        let mut input = self.stage.lines(input);
        let out = self.stage.write(output);
        let Some(line) = input.next().await else {
            return;
        };
        let asked: Value = serde_json::from_slice(&line).expect("a hello");
        let hello = json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"generation": 1, "version": "0.1.21", "framed": true, "methods": [
            "hello", "terminal.run", "terminal.get", "terminal.list", "terminal.kill", "terminal.rm", "terminal.attach", "machine.exec", "machine.list"
        ]}});
        drop(out.unbounded_send(format!("{hello}\n").into_bytes()));
        let mut channels = BTreeMap::new();
        while let Some((number, kind, payload)) = read_frame(&mut input).await {
            if number == 0 {
                let call = serde_json::from_slice(&payload).expect("a call");
                self.call(&call, &out, &mut channels);
            } else if let Some(channel) = channels.get(&number) {
                match kind {
                    DATA => drop(channel.terminal.keys.unbounded_send(payload)),
                    CREDIT => {
                        let more = payload.try_into().map_or(0, u32::from_le_bytes);
                        channel.credit.set(channel.credit.get() + i64::from(more));
                        channel.pump();
                    }
                    CLOSE => drop(channels.remove(&number)),
                    _ => {}
                }
            }
        }
        drop(link);
    }

    fn call(self: &Rc<Self>, call: &Value, out: &Bytes, channels: &mut BTreeMap<u32, Rc<Channel>>) {
        let id = call["id"].clone();
        let params = &call["params"];
        let out = out.clone();
        let reply = {
            let out = out.clone();
            move |answer: Answer| {
                let body = match answer {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
                };
                drop(out.unbounded_send(frame(0, DATA, body.to_string().as_bytes())));
            }
        };
        let terminal = params["terminal"].as_str().map(|id| {
            self.terminal(id)
                .ok_or_else(|| failure("not_found", format!("no terminal {id}")))
        });
        match (call["method"].as_str().unwrap_or_default(), terminal) {
            ("terminal.run", _) => reply(self.run(params)),
            ("terminal.list", _) => reply(Ok(self.list(params))),
            ("machine.list", _) => reply(Ok(json!({"machines": []}))),
            ("machine.exec", _) => {
                let core = Rc::clone(self);
                let params = params.clone();
                self.stage
                    .play(async move { reply(core.exec(&params).await) });
            }
            (_, Some(Err(error))) => reply(Err(error)),
            ("terminal.get", Some(Ok(terminal))) => reply(Ok(terminal.describe())),
            ("terminal.rm", Some(Ok(terminal))) => {
                if terminal.exit.borrow().is_none() {
                    reply(Err(failure(
                        "live",
                        format!("terminal {} is live", terminal.id),
                    )));
                    return;
                }
                self.terminals.borrow_mut().remove(&terminal.id);
                reply(Ok(json!({"removed": terminal.id})));
            }
            ("terminal.kill", Some(Ok(terminal))) => {
                let core = Rc::clone(self);
                self.stage.play(async move {
                    core.end(&terminal).await;
                    reply(Ok(json!({})));
                });
            }
            ("terminal.attach", Some(Ok(terminal))) => {
                let number = channels.keys().next_back().map_or(1, |last| last + 1);
                let channel = Rc::new(Channel {
                    number,
                    out,
                    terminal: Rc::clone(&terminal),
                    credit: Cell::new(WINDOW),
                    unsent: RefCell::new(paint(&terminal.output.borrow()).into_bytes()),
                    closed: Cell::new(false),
                });
                terminal.channels.borrow_mut().push(Rc::downgrade(&channel));
                reply(Ok(json!({"channel": number})));
                channel.pump();
                channels.insert(number, channel);
            }
            (method, _) => reply(Err(failure(
                "unknown_method",
                format!("no method {method}"),
            ))),
        }
    }

    pub fn run(self: &Rc<Self>, params: &Value) -> Answer {
        let words: Vec<&str> = params["argv"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let cwd = params["cwd"].as_str().unwrap_or("/");
        let [program, args @ ..] = &words[..] else {
            return Err(failure(
                "invalid_params",
                "argv must be a non-empty array".to_owned(),
            ));
        };
        self.started.set(self.started.get() + 1);
        let id = format!("t{}", self.started.get());
        let world = self.stage.world.borrow();
        let log =
            std::fs::File::create(world.logs().join(format!("terminal.{id}"))).expect("a log");
        let mut command = world.command(program);
        drop(world);
        for (name, value) in params["env"].as_object().into_iter().flatten() {
            if let Some(value) = value.as_str().filter(|_| !name.starts_with("HC_")) {
                command.env(name, value);
            }
        }
        command
            .args(args)
            .current_dir(cwd)
            .env("TERM", "xterm-256color")
            .env("HC_TERMINAL_ID", &id);
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("a log"))
            .stderr(log);
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        if !Path::new(cwd).is_dir() {
            return Err(failure(
                "spawn_failed",
                format!("cannot start {program}: no folder {cwd}"),
            ));
        }
        // The process preempts the world and may speak at once, but it is heard only after this has returned.
        let (process, ended) = self
            .stage
            .start(&mut command)
            .map_err(|error| failure("spawn_failed", format!("cannot start {program}: {error}")))?;
        let (keys, typed) = mpsc::unbounded();
        let terminal = Rc::new(Terminal {
            id: id.clone(),
            pid: process.pid,
            cwd: cwd.to_owned(),
            argv: params["argv"].clone(),
            labels: params["labels"].clone(),
            output: RefCell::default(),
            exit: RefCell::default(),
            channels: RefCell::default(),
            keys,
            typed: RefCell::new(Some(typed)),
        });
        self.terminals.borrow_mut().insert(id, Rc::clone(&terminal));
        self.stage.play({
            let terminal = Rc::clone(&terminal);
            async move {
                let status = ended.await.unwrap_or(0);
                let code = libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status));
                let reason = if code.is_some() { "exited" } else { "killed" };
                *terminal.exit.borrow_mut() =
                    Some(json!({"exit_code": code, "reason": reason, "signal": libc::WIFSIGNALED(status).then(|| libc::WTERMSIG(status))}));
                terminal.pump();
            }
        });
        Ok(terminal.describe())
    }

    /// The machine was off: nothing that ran in it is there any more.
    pub fn forget(&self) {
        self.terminals.borrow_mut().clear();
    }

    /// A kill hangs up (spikes/herdr-core-client/REPORT.md, Q7: `signal=1`).
    async fn end(&self, terminal: &Terminal) {
        drop(
            self.stage
                .world
                .borrow()
                .signal(-terminal.pid, libc::SIGHUP),
        );
        while terminal.exit.borrow().is_none() {
            self.stage.pause(1..5).await;
        }
    }

    fn list(&self, params: &Value) -> Value {
        let all = params["all"].as_bool().unwrap_or(false);
        let terminals = self.terminals.borrow();
        let wanted = |terminal: &&Rc<Terminal>| {
            (all || terminal.exit.borrow().is_none())
                && params["labels"].as_object().is_none_or(|labels| {
                    labels
                        .iter()
                        .all(|(name, value)| terminal.labels.get(name) == Some(value))
                })
        };
        json!({"terminals": terminals.values().filter(wanted).map(|terminal| terminal.describe()).collect::<Vec<_>>()})
    }

    async fn exec(&self, params: &Value) -> Answer {
        let words: Vec<&str> = params["argv"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let [program, args @ ..] = &words[..] else {
            return Err(failure("invalid_params", "no argv".to_owned()));
        };
        let mut command = self.stage.world.borrow().command(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = params["cwd"].as_str() {
            command.current_dir(cwd);
        }
        let (process, ended): (_, oneshot::Receiver<i32>) = self
            .stage
            .start(&mut command)
            .map_err(|error| failure("spawn_failed", format!("cannot start {program}: {error}")))?;
        let (Some(output), Some(errors)) = (process.stdout, process.stderr) else {
            panic!("a program without its pipes");
        };
        let output = self.stage.lines(output).all().await;
        let errors = self.stage.lines(errors).all().await;
        let status = ended.await.unwrap_or(0);
        Ok(json!({
            "code": libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status)),
            "signal": libc::WIFSIGNALED(status).then(|| libc::WTERMSIG(status)),
            "stdout": BASE64.encode(&output), "stderr": BASE64.encode(&errors),
            "truncated": false, "timed_out": false, "ms": 0,
        }))
    }
}

async fn read_frame(input: &mut Lines) -> Option<(u32, u8, Vec<u8>)> {
    let head = input.exactly(9).await?;
    let number =
        |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let payload = input.exactly(number(5) as usize).await?;
    Some((number(0), head[4], payload))
}
