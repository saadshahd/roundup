//! The roundup App as far as roundup's Daemon can tell: it starts it, keeps it running and speaks for the user.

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

/// How long the App waits before it starts a Daemon that crashed, each time longer; then it gives up.
const AGAIN: [u64; 3] = [1, 3, 9];
const READY: Duration = Duration::from_secs(10);
const CALL: Duration = Duration::from_secs(30);
/// Longer than any fault lasts, with the user's own time to open the App again.
const PATIENCE: Duration = Duration::from_mins(10);
const CLOSE: Duration = Duration::from_secs(9);

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// roundup answered no.
    Refused(String),
    /// The call was sent, and no answer came.
    Cut(String),
    /// roundup is not there, so the call was not sent.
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
    /// When the Daemon last began to serve, by the clock on the wall.
    up: Cell<u64>,
    running: RefCell<Option<Running>>,
    /// Closing it is how the App asks the Daemon to stop.
    lifeline: RefCell<Option<ChildStdin>>,
    leaving: Cell<bool>,
    /// Counts the times that the user opened the App; what an earlier one still does, it leaves.
    opened: Cell<u32>,
    starts: Cell<u32>,
    gave_up: Cell<bool>,
}

impl Connection {
    async fn call(&self, stage: &Stage, method: &str, params: Value) -> Reply {
        let id = self.next.replace(self.next.get() + 1);
        let (tell, told) = oneshot::channel();
        self.calls.borrow_mut().insert(id, tell);
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        drop(self.out.unbounded_send(format!("{line}\n").into_bytes()));
        match stage.within(CALL, told).await {
            Some(Ok(reply)) => reply,
            Some(Err(_)) => Err(Failure::Cut(
                "roundup went away before it answered".to_owned(),
            )),
            None => Err(Failure::Cut("no answer in 30 s".to_owned())),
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

    /// Starts the Daemon and starts it again each time that it ends by itself.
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
                app.stage.sleep(Duration::from_secs(*wait)).await;
                if over(&app) {
                    return;
                }
            }
        });
    }

    /// One life of the Daemon; whether it ever served.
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
            // It has to sort after the project (`crates/agents/src/agy/launch.rs`), as /var/tmp does after a real home.
            .env("ROUNDUP_AGY_DIR", root.join("tmp"));
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log);
        let (process, ended) = self.stage.start(&mut command).expect("rupd starts");
        let pid = process.pid;
        *self.lifeline.borrow_mut() = process.stdin;
        let mut said = self.stage.lines(process.stdout.expect("rupd's output"));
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
        // What rupd still prints is of no interest, but its pipe has to stay open.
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

    /// Whether the program that said this about itself works in this App's Project.
    pub fn is_home_of(&self, hello: &Value) -> bool {
        let socket = hello["env"]["RUPD_SOCKET"].as_str().unwrap_or_default();
        socket.contains(self.project_name())
    }

    pub fn up(&self) -> u64 {
        self.up.get()
    }

    pub fn pid(&self) -> Option<i32> {
        self.running.borrow().as_ref().map(|running| running.pid)
    }

    /// Whether the App stands there with a message that the Daemon does not start.
    pub fn gave_up(&self) -> bool {
        self.gave_up.get()
    }

    /// Returns once the Daemon serves, or `false` when it did not for ten minutes.
    pub async fn served(&self) -> bool {
        let since = self.stage.now();
        while self.running.borrow().is_none() {
            if self.stage.now() > since + PATIENCE {
                return false;
            }
            self.stage.sleep(Duration::from_millis(100)).await;
        }
        true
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

    /// Asks until roundup answers; for questions only, which change nothing.
    pub async fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        loop {
            if !self.served().await {
                return Err("the Daemon did not serve for ten minutes".to_owned());
            }
            match self.call(method, params.clone()).await {
                Ok(value) => return Ok(value),
                Err(Failure::Refused(why)) => return Err(why),
                Err(Failure::Cut(_) | Failure::Away) => {
                    self.stage.sleep(Duration::from_secs(1)).await
                }
            }
        }
    }

    /// The user quits the App; whether it was open.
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
                self.stage.sleep(Duration::from_millis(50)).await;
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
