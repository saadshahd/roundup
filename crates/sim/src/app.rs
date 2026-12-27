use crate::stage::{Bytes, Stage};
use crate::trace::{Note, Trace};
use futures::channel::oneshot;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{ChildStdin, Stdio};
use std::rc::Rc;
use std::time::Duration;

pub const AGAIN: [u64; 3] = [1, 3, 9];
pub const READY: Duration = Duration::from_secs(10);
pub const CALL: Duration = Duration::from_secs(30);
pub const RECEIPT_CALL: Duration = Duration::from_secs(160);
const PATIENCE: Duration = Duration::from_mins(10);
pub const CLOSE: Duration = Duration::from_secs(9);

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Refused(String),
    Cut(String),
    Away,
}

type Reply = Result<Value, Failure>;

struct Connection {
    out: Bytes,
    calls: RefCell<BTreeMap<u64, oneshot::Sender<Reply>>>,
    next: Cell<u64>,
}

struct Running {
    pid: i32,
    connection: Rc<Connection>,
}

pub struct App {
    stage: Rc<Stage>,
    trace: Rc<RefCell<Trace>>,
    pub project: PathBuf,
    up: Cell<u64>,
    running: RefCell<Option<Running>>,
    lifeline: RefCell<Option<ChildStdin>>,
    leaving: Cell<bool>,
    opened: Cell<u32>,
    starts: Cell<u32>,
    gave_up: Cell<bool>,
}

fn bound_of(method: &str, params: &Value) -> Duration {
    match method {
        "agent.restartMode" | "agent.prompt" => RECEIPT_CALL,
        "rail.startDoor" if params.get("prompt").is_some_and(|prompt| !prompt.is_null()) => {
            RECEIPT_CALL
        }
        _ => CALL,
    }
}

impl Connection {
    async fn call(&self, stage: &Stage, method: &str, params: Value) -> Reply {
        let id = self.next.replace(self.next.get() + 1);
        let (tell, told) = oneshot::channel();
        self.calls.borrow_mut().insert(id, tell);
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        drop(self.out.unbounded_send(format!("{line}\n").into_bytes()));
        let limit = bound_of(method, &params);
        match stage.within(limit, told).await {
            Some(Ok(reply)) => reply,
            Some(Err(_)) => Err(Failure::Cut(
                "roundup went away before it answered".to_owned(),
            )),
            None => Err(Failure::Cut(format!("no answer in {} s", limit.as_secs()))),
        }
    }
}

impl App {
    pub fn new(stage: &Rc<Stage>, trace: &Rc<RefCell<Trace>>, project: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            stage: Rc::clone(stage),
            trace: Rc::clone(trace),
            project,
            up: Cell::default(),
            running: RefCell::default(),
            lifeline: RefCell::default(),
            leaving: Cell::new(false),
            opened: Cell::new(0),
            starts: Cell::new(0),
            gave_up: Cell::new(false),
        })
    }

    fn tell(&self, text: &str, phase: Option<&'static str>) {
        let note = Note {
            phase,
            ..Note::new("roundup", text)
        };
        self.trace.borrow_mut().add(self.stage.now(), note);
    }

    pub fn open(self: &Rc<Self>) {
        self.leaving.set(false);
        self.gave_up.set(false);
        self.opened.set(self.opened.get() + 1);
        let app = Rc::clone(self);
        let mine = self.opened.get();
        let over = move |app: &Self| app.leaving.get() || app.opened.get() != mine;
        self.stage.play(async move {
            let mut crashes = 0;
            loop {
                let served = app.once().await;
                if over(&app) {
                    return;
                }
                crashes = if served { 1 } else { crashes + 1 };
                let Some(wait) = AGAIN.get(crashes - 1) else {
                    app.gave_up.set(true);
                    app.tell("roundup says that it cannot start", None);
                    return;
                };
                app.stage.after(Duration::from_secs(*wait)).await;
                if over(&app) {
                    return;
                }
            }
        });
    }

    async fn once(self: &Rc<Self>) -> bool {
        let start = self.starts.replace(self.starts.get() + 1);
        let prefix = if start == 0 {
            String::new()
        } else {
            format!("{start}-")
        };
        let (root, logs, mut command) = {
            let world = self.stage.world.borrow();
            (
                world.root().to_owned(),
                world.logs().to_owned(),
                world.command("rupd"),
            )
        };
        let socket = root.join(format!("run/{prefix}{}.sock", self.project_name()));
        let log = std::fs::File::create(logs.join(format!("rupd-{}.{start}", self.project_name())))
            .expect("a log");
        command
            .arg(&self.project)
            .args(["--attached", "--notify-bound"])
            .current_dir(&self.project);
        command
            .env("RUPD_SOCKET", &socket)
            .env("ROUNDUP_DATA_DIR", root.join("home/.roundup"))
            .env("ROUNDUP_AGY_DIR", root.join("tmp"));
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log);
        let (running, ended) = self.stage.start(&mut command).expect("rupd starts");
        let pid = running.pid;
        *self.lifeline.borrow_mut() = running.stdin;
        let mut said = self.stage.lines(running.stdout.expect("rupd's output"));
        let bound = self.stage.within(READY, async {
            while let Some(line) = said.next().await {
                if let Some(secret) = String::from_utf8_lossy(&line).strip_prefix("rupd-bound ") {
                    return Some(secret.to_owned());
                }
            }
            None
        });
        let mut served = false;
        match bound.await {
            Some(Some(secret)) => {
                if let Some(connection) = self.connect(&socket)
                    && connection
                        .call(&self.stage, "app.attest", json!({"secret": secret}))
                        .await
                        .is_ok()
                    && connection
                        .call(&self.stage, "daemon.ping", Value::Null)
                        .await
                        .is_ok()
                {
                    served = true;
                    if start > 0 {
                        self.tell("roundup is back", Some("up"));
                    }
                    self.up.set(self.stage.world.borrow().clock().now_wall_ms());
                    *self.running.borrow_mut() = Some(Running { pid, connection });
                }
            }
            Some(None) => {}
            None => drop(self.stage.world.borrow().signal(pid, libc::SIGKILL)),
        }
        let status = ended.await.unwrap_or(0);
        drop(said);
        *self.running.borrow_mut() = None;
        if !self.leaving.get() {
            let how = if libc::WIFSIGNALED(status) {
                "roundup is stopped dead"
            } else {
                "roundup ends by itself"
            };
            self.tell(how, Some("down"));
        }
        served
    }

    fn connect(self: &Rc<Self>, socket: &std::path::Path) -> Option<Rc<Connection>> {
        let stream = UnixStream::connect(socket).ok()?;
        let mut lines = self.stage.lines(stream.try_clone().ok()?);
        let connection = Rc::new(Connection {
            out: self.stage.write(stream),
            calls: RefCell::default(),
            next: Cell::new(1),
        });
        let calls = Rc::downgrade(&connection);
        self.stage.play(async move {
            while let Some(line) = lines.next().await {
                let Some(connection) = calls.upgrade() else {
                    return;
                };
                let message: Value = serde_json::from_slice(&line).expect("rupd speaks JSON");
                let Some(call) = message["id"]
                    .as_u64()
                    .and_then(|id| connection.calls.borrow_mut().remove(&id))
                else {
                    continue;
                };
                let reply = match message.get("error") {
                    Some(error) => Err(Failure::Refused(
                        error["message"].as_str().unwrap_or_default().to_owned(),
                    )),
                    None => Ok(message["result"].clone()),
                };
                drop(call.send(reply));
            }
            if let Some(connection) = calls.upgrade() {
                connection.calls.borrow_mut().clear();
            }
        });
        Some(connection)
    }

    fn project_name(&self) -> &str {
        let name = self.project.file_name().and_then(|name| name.to_str());
        name.expect("a Project has a plain name")
    }

    pub fn pid(&self) -> Option<i32> {
        self.running.borrow().as_ref().map(|running| running.pid)
    }

    pub fn gave_up(&self) -> bool {
        self.gave_up.get()
    }

    pub fn is_home_of(&self, hello: &Value) -> bool {
        let socket = hello["env"]["RUPD_SOCKET"].as_str().unwrap_or_default();
        socket.contains(self.project_name())
    }

    pub fn up(&self) -> u64 {
        self.up.get()
    }

    pub async fn served(&self) -> bool {
        let since = self.stage.now();
        while self.running.borrow().is_none() {
            if self.stage.now() > since + PATIENCE {
                return false;
            }
            self.stage.after(Duration::from_millis(100)).await;
        }
        true
    }

    pub fn starts(&self) -> u32 {
        self.starts.get()
    }

    pub async fn call(&self, method: &str, params: Value) -> Reply {
        let connection = self
            .running
            .borrow()
            .as_ref()
            .map(|running| Rc::clone(&running.connection));
        match connection {
            Some(connection) => connection.call(&self.stage, method, params).await,
            None => Err(Failure::Away),
        }
    }

    pub async fn call_at(
        self: &Rc<Self>,
        socket: &std::path::Path,
        method: &str,
        params: Value,
    ) -> Reply {
        match self.connect(socket) {
            Some(connection) => connection.call(&self.stage, method, params).await,
            None => Err(Failure::Away),
        }
    }

    pub async fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        loop {
            if !self.served().await {
                return Err("the Daemon did not serve for ten minutes".to_owned());
            }
            match self.call(method, params.clone()).await {
                Ok(value) => return Ok(value),
                Err(Failure::Refused(why)) => return Err(why),
                Err(Failure::Cut(_) | Failure::Away) => {
                    self.stage.after(Duration::from_secs(1)).await
                }
            }
        }
    }

    pub async fn quit(&self) -> bool {
        if self.leaving.replace(true) {
            return false;
        }
        self.gave_up.set(false);
        let pid = self.pid();
        self.tell("You quit roundup", Some("down"));
        drop(self.lifeline.borrow_mut().take());
        let gone = async {
            while pid.is_some_and(|pid| self.stage.world.borrow().alive(pid)) {
                self.stage.after(Duration::from_millis(50)).await;
            }
        };
        if self.stage.within(CLOSE, gone).await.is_none()
            && let Some(pid) = pid
        {
            drop(self.stage.world.borrow().signal(pid, libc::SIGKILL));
        }
        true
    }
}
