use backon::{ConstantBuilder, RetryableWithContext};

pub async fn within<T>(
    what: &str,
    bound: std::time::Duration,
    wait: impl std::future::Future<Output = T>,
) -> T {
    tokio::time::timeout(bound, wait)
        .await
        .unwrap_or_else(|_| panic!("no {what} within {bound:?}"))
}

pub async fn until<T>(
    bound: std::time::Duration,
    what: &str,
    mut probe: impl FnMut() -> Option<T>,
) -> T {
    until_async(bound, what, async || probe()).await
}

pub async fn until_async<T>(
    bound: std::time::Duration,
    what: &str,
    probe: impl AsyncFnMut() -> Option<T>,
) -> T {
    let every = ConstantBuilder::default()
        .with_delay(std::time::Duration::from_millis(25))
        .without_max_times();
    within(what, bound, async {
        let (_, found) = attempt::<T, _>.retry(every).context(probe).await;
        found.expect("attempts have no limit")
    })
    .await
}

async fn attempt<T, P: AsyncFnMut() -> Option<T>>(mut probe: P) -> (P, Result<T, ()>) {
    let found = probe().await.ok_or(());
    (probe, found)
}

pub const REPLY_BOUND: std::time::Duration = std::time::Duration::from_secs(30);

pub async fn recv<T>(what: &str, rx: &mut tokio::sync::mpsc::UnboundedReceiver<T>) -> T {
    within(what, REPLY_BOUND, rx.recv())
        .await
        .unwrap_or_else(|| panic!("the channel closed before {what}"))
}

pub async fn request_of(
    requests: &mut tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
    method: &str,
) -> serde_json::Value {
    within(&format!("{method} request"), REPLY_BOUND, async {
        loop {
            let request = requests.recv().await.expect("the stand-in saw the call");
            if request["method"] == method {
                return request["params"].clone();
            }
        }
    })
    .await
}

pub trait Call {
    fn call(
        &self,
        method: &str,
        params: impl serde::Serialize + Send,
    ) -> impl std::future::Future<Output = Result<serde_json::Value, rpc::RpcError>> + Send;
}

impl Call for rpc::Client {
    async fn call(
        &self,
        method: &str,
        params: impl serde::Serialize + Send,
    ) -> Result<serde_json::Value, rpc::RpcError> {
        within(
            &format!("reply to {method}"),
            REPLY_BOUND,
            self.request(method, params),
        )
        .await
    }
}
pub fn report_delivery(
    instructions: &contracts::agent::Instructions,
    attempt: Option<&str>,
    named: &str,
) -> Result<contracts::agent::InstructionDelivery, rpc::RpcError> {
    crate::evidence::report_delivery(instructions, attempt, named)
}

pub fn record_report(daemon: &super::Daemon, id: &str, attempt: &str) {
    record_keyed_report(daemon, id, attempt, "k", "done").unwrap();
}

pub fn reports_of(daemon: &super::Daemon, id: &str) -> usize {
    daemon
        .sender
        .get()
        .unwrap()
        .result_reports(id)
        .unwrap()
        .len()
}

pub fn record_keyed_report(
    daemon: &super::Daemon,
    id: &str,
    attempt: &str,
    key: &str,
    result: &str,
) -> Result<(), String> {
    let report = serde_json::from_value(serde_json::json!({
            "order_revision": null, "report": "", "attempt": attempt, "home": null,
            "author": {"kind":"agent","id":id,"parent":null},
            "request": {"project":"p","id":id,"key":key,"delivery":"1",
                "target":{"id":"t","revision":"1"},"output":{"project":"p","id":"d"},
                "result":result,"next":"","state":"reported",
                "check":{"kind":"unsupported","source":"s"}},
            "instruction": {"revision":"1","agent":id,"workstream":null,"kind":"message","message":1,"text":"t"},
            "publication": {"project":"p","id":"d","maker":{"kind":"agent","id":id,"parent":null},
                "maker_name":"m","home":null,"title":"t","published_at":0,
                "target":{"kind":"file","path":"x","revision":1,"length":1,"sha256":"s"}},
        }))
        .unwrap();
    daemon
        .sender
        .get()
        .unwrap()
        .record_result(report)
        .map(drop)
        .map_err(|e| format!("{e:?}"))
}

use super::*;
pub use terminal::test_core;
pub async fn serve_memory_output(
    socket: tokio::net::UnixStream,
    outputs: Vec<(String, mpsc::Receiver<terminal::Output>)>,
) -> io::Result<()> {
    output::serve_memory(socket, outputs).await
}

pub fn core_command(
    home: &Path,
    session: &str,
    path: &std::ffi::OsStr,
    args: &[&str],
) -> rpc::busy::Command {
    assert!(
        !session.is_empty() && session != "roundup",
        "test core session must be isolated, got {session:?}"
    );
    let mut command = rpc::busy::command(terminal::test_core().expect("no test core"));
    command
        .env_clear()
        .env("HOME", home)
        .env("HC_SESSION", session)
        .env("PATH", path)
        .args(args)
        .stderr(std::process::Stdio::null());
    command
}

use async_trait::async_trait;
use contracts::agent::{Inbox, RailNode};
use contracts::{Kind, Status};
use parking_lot::Mutex;

#[derive(Default)]
pub struct ReplyState {
    bus: Bus,
    pub messages: std::sync::OnceLock<std::sync::Weak<messages::Messages>>,
    pub nodes: Mutex<Vec<RailNode>>,
    pub entries: Mutex<Vec<(String, u32, String, String)>>,
    pub written: tokio::sync::Notify,
    pub terminal_writes: Mutex<usize>,
}

#[async_trait]
impl Module for ReplyState {
    fn namespaces(&self) -> &'static [&'static str] {
        &["rail", "agent", "terminal"]
    }
    async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
        match method {
            "rail.tree" => rpc::reply(&*self.nodes.lock()),
            "agent.channelUp" => Ok(Value::Null),
            "terminal.write" => {
                *self.terminal_writes.lock() += 1;
                Ok(Value::Null)
            }
            _ => Err(RpcError::method_not_found(method)),
        }
    }
}
#[async_trait]
impl agents::RailRead for ReplyState {
    fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        Ok(self.nodes.lock().clone())
    }
}
#[async_trait]
impl messages::NoteInbox for ReplyState {
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    async fn write(
        &self,
        id: &str,
        notes: &[agents::claude_code::inbox::Entry],
    ) -> Result<(), Inbox> {
        self.entries.lock().extend(
            notes
                .iter()
                .map(|n| (id.into(), n.id, n.from.clone(), n.text.clone())),
        );
        self.written.notify_one();
        Ok(())
    }
}
impl ReplyState {
    pub fn status(&self, id: &str, kind: Kind) {
        self.status_labelled(id, kind, "");
    }

    pub fn status_labelled(&self, id: &str, kind: Kind, label: &str) {
        let mut nodes = self.nodes.lock();
        let node = nodes.iter_mut().find(|n| n.id == id).unwrap();
        node.door_mut().unwrap().status = Some(Status {
            kind,
            label: label.into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        });
        let revision = node.status_revision().unwrap().next();
        if let Some(door) = node.door_mut() {
            door.status_revision = revision;
        }
        let event = contracts::agent::StatusEvent {
            end: None,
            ended: false,
            id: id.into(),
            attempt: node.attempt().unwrap(),
            status_revision: node.status_revision().unwrap(),
            status: node.status().cloned().unwrap(),
        };
        drop(nodes);
        self.bus.emit(
            Actor::daemon(),
            contracts::EventData::AgentStatus(Box::new(event)),
        );
    }
}

pub fn daemon_with_clock(
    project: &Path,
    data: &Path,
    launcher: agents::claude_code::Launcher,
    clock: impl Fn() -> i64 + Send + Sync + 'static,
) -> (Daemon, Watchers) {
    assert!(data.is_absolute(), "test data directory must be absolute");
    Daemon::open_stores(project, data, Observers::default(), |own| {
        own.with_launcher_for_test(launcher).with_clock(clock)
    })
    .unwrap()
}

pub fn daemon_with_receipt_bound(
    project: &Path,
    data: &Path,
    launcher: agents::claude_code::Launcher,
    clock: impl Fn() -> i64 + Send + Sync + 'static,
    bound: std::time::Duration,
) -> (Daemon, Watchers) {
    assert!(data.is_absolute(), "test data directory must be absolute");
    Daemon::open_stores(project, data, Observers::default(), |own| {
        own.with_launcher_for_test(launcher)
            .with_clock(clock)
            .with_steer_bound(bound)
            .with_receipt_bound(bound)
    })
    .unwrap()
}

pub fn daemon_with_awake_clock(
    project: &Path,
    data: &Path,
    launcher: agents::claude_code::Launcher,
    clock: impl Fn() -> i64 + Send + Sync + 'static,
    awake: impl Fn() -> i64 + Send + Sync + 'static,
) -> (Daemon, Watchers) {
    assert!(data.is_absolute(), "test data directory must be absolute");
    Daemon::open_stores(project, data, Observers::default(), |own| {
        own.with_launcher_for_test(launcher)
            .with_clock(clock)
            .with_awake_clock(awake)
    })
    .unwrap()
}

pub fn daemon_with_gh(
    project: &Path,
    data: &Path,
    launcher: agents::claude_code::Launcher,
    gh: std::path::PathBuf,
) -> (Daemon, Watchers) {
    assert!(data.is_absolute(), "test data directory must be absolute");
    Daemon::open_stores(project, data, Observers::default(), |own| {
        own.with_launcher_for_test(launcher).with_gh_for_test(gh)
    })
    .unwrap()
}

pub fn hold_pads(daemon: &Daemon) -> impl Sized + '_ {
    daemon.pads.hold()
}

pub fn daemon_with_messages_fault(
    project: &Path,
    data: &Path,
    launcher: agents::claude_code::Launcher,
    clock: impl Fn() -> i64 + Send + Sync + 'static,
    fault: &str,
) -> (Daemon, Watchers) {
    assert!(data.is_absolute(), "test data directory must be absolute");
    let observers = Observers {
        messages_fault: Some(fault.to_owned()),
        ..Observers::default()
    };
    Daemon::open_stores(project, data, observers, |own| {
        own.with_launcher_for_test(launcher).with_clock(clock)
    })
    .unwrap()
}

pub fn reply_daemon(dir: &Path, door: bool) -> (Daemon, Watchers, Arc<ReplyState>) {
    let (daemon, watchers, state, _) =
        reply_daemon_with(dir, door, Arc::new(|| 1000), Arc::new(|_| Ok(())));
    (daemon, watchers, state)
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
pub fn reply_daemon_with(
    dir: &Path,
    door: bool,
    clock: messages::Clock,
    fault: messages::Fault,
) -> (Daemon, Watchers, Arc<ReplyState>, Arc<messages::Messages>) {
    let dir = dir.to_path_buf();
    let (mut daemon, watchers) = std::thread::spawn(move || Daemon::open_in(&dir, &dir).unwrap())
        .join()
        .unwrap();
    let state = Arc::new(ReplyState {
        bus: daemon.bus.clone(),
        ..Default::default()
    });
    for id in ["1", "2"] {
        let node: RailNode = serde_json::from_value(json!({
            "id":id,"kind":if door && id == "1" {"workstream"} else {"agent"},"name":id,"parent":null,"order":0,
            "status":{"kind":"working","label":"","since":0,"finished":"0"},"attempt":"1","status_revision":"1",
            "terminal_id":format!("t-{id}"),"worktree":null,"can_resume":false,"yolo":false,
            "channel":null,"stray":[],"model":null,"effort":null,"work":null,"auto":false
        })).unwrap();
        let db = rusqlite::Connection::open(daemon.project.join("project.db")).unwrap();
        db.execute(
            "INSERT OR IGNORE INTO nodes(id,kind,name,ord) VALUES(?1,?2,?1,0)",
            rusqlite::params![
                id,
                if door && id == "1" {
                    "workstream"
                } else {
                    "agent"
                }
            ],
        )
        .unwrap();
        state.nodes.lock().push(node);
    }
    let messages = Arc::new(
        messages::Messages::open_with(
            &daemon.project,
            daemon.bus.clone(),
            state.clone(),
            messages::Env {
                touches: daemon.touches.clone(),
                clock,
                fault,
            },
        )
        .unwrap(),
    );
    messages.set_inbox(state.clone());
    assert!(state.messages.set(Arc::downgrade(&messages)).is_ok());
    messages.listen();
    daemon.register(messages.clone());
    daemon.register(state.clone());
    daemon.rail = state.clone();
    (daemon, watchers, state, messages)
}

pub struct PhoneSessions(crate::phone::Access);

impl PhoneSessions {
    pub fn kept_in(dir: &std::path::Path, later: std::time::Duration) -> Self {
        let access = crate::phone::Access::new(crate::phone::Clock::new());
        access.clock().advance(later);
        access.restore(dir);
        Self(access)
    }

    pub fn sign_in(&self, label: &str) -> u32 {
        let crate::phone::SignIn::Granted(token) = self.0.sign_in(&self.0.issue_code(), label)
        else {
            panic!("the phone was refused");
        };
        self.0.session(&token).unwrap().0
    }

    pub fn open(&self, id: u32, open: contracts::phone::PhoneOpen) {
        self.0.set_open(id, Some(open));
    }

    pub fn phones(&self) -> Vec<crate::SignedIn> {
        self.0.phones()
    }
}

pub async fn hold_auto_gate(daemon: &Daemon) -> tokio::sync::OwnedMutexGuard<()> {
    daemon.auto.hold().await
}
