//! What each pretend agent program has as a process: a stand-in that starts, listens and ends for it.

use crate::link::{Link, Packet};
use crate::stage::{Bytes, Lines, Stage};
use futures::channel::{mpsc, oneshot};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::Duration;

pub struct Child {
    pub pid: i32,
    pub input: Bytes,
    pub output: Lines,
    pub exit: oneshot::Receiver<i32>,
}

pub struct Process {
    pub stage: Rc<Stage>,
    link: Link,
    next: Cell<u64>,
    exits: RefCell<BTreeMap<u64, oneshot::Sender<i32>>>,
    starts: RefCell<BTreeMap<u64, oneshot::Sender<i32>>>,
    listener: RefCell<Option<oneshot::Sender<OwnedFd>>>,
    /// The sockets that it listens on.
    ears: RefCell<Vec<RawFd>>,
}

/// The value after an option of a command line.
pub fn flag(args: &[&str], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| *arg == name)
        .and_then(|at| args.get(at + 1))
        .map(|value| (*value).to_owned())
}

pub fn words(value: &Value) -> Vec<&str> {
    let items = value.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).collect()
}

impl Process {
    pub fn new(stage: &Rc<Stage>, link: Link) -> Self {
        Self {
            stage: Rc::clone(stage),
            link,
            next: Cell::new(1),
            exits: RefCell::default(),
            starts: RefCell::default(),
            listener: RefCell::default(),
            ears: RefCell::default(),
        }
    }

    /// A number that this process has not used.
    pub fn number(&self) -> u64 {
        self.next.replace(self.next.get() + 1)
    }

    /// Takes in what the stand-in says until it is gone.
    pub async fn hear(&self, mut said: mpsc::UnboundedReceiver<Packet>) {
        use futures::StreamExt;
        while let Some(packet) = said.next().await {
            self.take(packet);
        }
        // The kernel closes them with the process; only then is a caller refused.
        for ear in self.ears.take() {
            self.stage.unwatch(ear);
        }
    }

    fn take(&self, packet: Packet) {
        let id = packet.body["id"].as_u64().unwrap_or_default();
        match packet.body["ev"].as_str() {
            Some("started") => {
                if let Some(tell) = self.starts.borrow_mut().remove(&id) {
                    let _ = tell.send(packet.body["pid"].as_i64().unwrap_or_default() as i32);
                }
            }
            Some("exited") => {
                if let Some(tell) = self.exits.borrow_mut().remove(&id) {
                    let _ = tell.send(packet.body["code"].as_i64().unwrap_or(-1) as i32);
                }
            }
            Some("listening") => {
                if let (Some(tell), Some(fd)) = (
                    self.listener.borrow_mut().take(),
                    packet.fds.into_iter().next(),
                ) {
                    drop(tell.send(fd));
                }
            }
            other => panic!("a stand-in said {other:?}: {}", packet.body),
        }
    }

    /// Ends the process; nothing after this runs.
    pub async fn leave(&self, code: i32) {
        self.link.tell(&json!({"op": "exit", "code": code}), &[]);
        futures::future::pending::<()>().await;
    }

    pub async fn start(&self, argv: &[&str], env: &Value) -> Option<Child> {
        let id = self.number();
        let (their_input, input) = std::io::pipe().expect("a pipe");
        let (output, their_output) = std::io::pipe().expect("a pipe");
        let errors = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.stage.world.borrow().logs().join("rup"))
            .expect("a log");
        let (tell, started) = oneshot::channel();
        self.starts.borrow_mut().insert(id, tell);
        let (tell, exit) = oneshot::channel();
        self.exits.borrow_mut().insert(id, tell);
        self.link.tell(
            &json!({"op": "spawn", "id": id, "argv": argv, "env": env}),
            &[
                their_input.as_raw_fd(),
                their_output.as_raw_fd(),
                errors.as_raw_fd(),
            ],
        );
        drop((their_input, their_output));
        let pid = started.await.ok()?;
        Some(Child {
            pid,
            input: self.stage.write(input),
            output: self.stage.lines(output),
            exit,
        })
    }

    /// Gives a program its input and takes what it prints; after the limit it and all that it started are killed, and
    /// nothing comes back.
    pub async fn ask(
        &self,
        argv: &[&str],
        env: &Value,
        input: String,
        limit: Duration,
    ) -> Option<Vec<u8>> {
        let child = self.start(argv, env).await?;
        drop(child.input.unbounded_send(input.into_bytes()));
        drop(child.input);
        let (output, exit) = (child.output, child.exit);
        let ends = async {
            let printed = output.all().await;
            exit.await.unwrap_or(-1);
            printed
        };
        let printed = self.stage.within(limit, ends).await;
        if printed.is_none() {
            drop(self.stage.world.borrow().signal(-child.pid, libc::SIGKILL));
        }
        printed
    }

    /// Listens on a Unix socket and gives each connection.
    pub async fn listen(&self, path: &str) -> mpsc::UnboundedReceiver<UnixStream> {
        let (tell, listening) = oneshot::channel();
        *self.listener.borrow_mut() = Some(tell);
        self.link.tell(&json!({"op": "listen", "path": path}), &[]);
        let listener = listening.await.expect("the process lives");
        let (tell, calls) = mpsc::unbounded();
        let listener = std::os::unix::net::UnixListener::from(listener);
        listener.set_nonblocking(true).expect("a listener");
        self.ears.borrow_mut().push(listener.as_raw_fd());
        self.stage
            .watch(listener.as_raw_fd(), move || match listener.accept() {
                Ok((stream, _)) => tell.unbounded_send(stream).is_ok(),
                Err(error) => error.kind() == std::io::ErrorKind::WouldBlock,
            });
        calls
    }
}
