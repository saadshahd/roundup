use std::future::Future;
use std::pin::Pin;

use super::host::{CORE_TIMEOUT, Relink};
use super::*;

const REATTACH_HISTORY: u32 = 5000;
const LONGEST_WAIT: Duration = Duration::from_secs(5);

type Connect = dyn Fn(String) -> Pin<Box<dyn Future<Output = herdr::Result<herdr::Conn>> + Send>>
    + Send
    + Sync;

pub(super) struct Link {
    pub(super) conn: Arc<herdr::Conn>,
    pub(super) tx: herdr::Sender,
}

pub(super) struct Remotes {
    conns: tokio::sync::Mutex<BTreeMap<String, Arc<herdr::Conn>>>,
    reach: watch::Sender<BTreeMap<String, bool>>,
    connect: Box<Connect>,
}

impl Remotes {
    pub(super) fn ssh() -> Self {
        Self::with(|host| {
            Box::pin(async move { herdr::Conn::connect_ssh(&host, CORE_TIMEOUT).await })
        })
    }

    pub(super) fn with(
        connect: impl Fn(String) -> Pin<Box<dyn Future<Output = herdr::Result<herdr::Conn>> + Send>>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            conns: Default::default(),
            reach: watch::channel(BTreeMap::new()).0,
            connect: Box::new(connect),
        }
    }

    pub(super) fn reachability(&self) -> BTreeMap<String, bool> {
        self.reach.borrow().clone()
    }

    fn mark(&self, machine: &str, reachable: bool) {
        self.reach
            .send_if_modified(|all| all.insert(machine.to_owned(), reachable) != Some(reachable));
    }

    pub(super) async fn conn(&self, machine: &str, host: &str) -> Result<Arc<herdr::Conn>, Error> {
        let mut conns = self.conns.lock().await;
        if let Some(conn) = conns.get(machine).filter(|conn| !conn.is_closed()) {
            return Ok(Arc::clone(conn));
        }
        match (self.connect)(host.to_owned()).await {
            Ok(conn) => {
                let conn = Arc::new(conn);
                conns.insert(machine.to_owned(), Arc::clone(&conn));
                self.mark(machine, true);
                Ok(conn)
            }
            Err(err) => {
                conns.remove(machine);
                self.mark(machine, false);
                Err(Error::internal(format!("{machine}: {}", Error::core(&err))))
            }
        }
    }
}

pub(super) fn check_machine(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.starts_with('-')
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(invalid(format!("not an ssh name: {name:?}")));
    }
    Ok(())
}

async fn pause(wait: Duration) {
    tokio::time::sleep(wait).await;
}

enum Step {
    Retry,
    Gone(Arc<herdr::Conn>),
    Live(Arc<herdr::Conn>, herdr::Stream),
}

pub(super) fn relink(
    remotes: Arc<Remotes>,
    machine: String,
    host: String,
    core_id: String,
    link: Arc<Mutex<Link>>,
    screen: Arc<Mutex<ScreenState>>,
) -> Relink {
    Box::new(move || {
        let (remotes, machine, host) = (remotes.clone(), machine.clone(), host.clone());
        let (core_id, link, screen) = (core_id.clone(), link.clone(), screen.clone());
        Box::pin(async move {
            let mut wait = Duration::from_millis(250);
            loop {
                remotes.mark(&machine, false);
                let step = async {
                    let Ok(conn) = remotes.conn(&machine, &host).await else {
                        return Step::Retry;
                    };
                    match conn
                        .call("terminal.get", serde_json::json!({"terminal": core_id}))
                        .await
                    {
                        Ok(got) if got.get("state").and_then(Value::as_str) == Some("live") => {}
                        Ok(_) => return Step::Gone(conn),
                        Err(herdr::Error::Rpc(err)) if err.kind == "not_found" => {
                            return Step::Gone(conn);
                        }
                        Err(_) => return Step::Retry,
                    }
                    let (cols, rows) = match screen.lock() {
                        Ok(state) => (state.cols, state.rows),
                        Err(_) => return Step::Gone(conn),
                    };
                    match conn.attach(&core_id, cols, rows, REATTACH_HISTORY).await {
                        Ok(stream) => {
                            stream.resize(cols, rows);
                            Step::Live(conn, stream)
                        }
                        Err(_) => Step::Retry,
                    }
                }
                .await;
                match step {
                    Step::Retry => {
                        pause(wait).await;
                        wait = (wait * 2).min(LONGEST_WAIT);
                    }
                    Step::Gone(conn) => {
                        if let Ok(mut link) = link.lock() {
                            link.conn = conn;
                        }
                        return None;
                    }
                    Step::Live(conn, stream) => {
                        if let Ok(mut link) = link.lock() {
                            link.conn = conn;
                            link.tx = stream.sender();
                        }
                        return Some(stream);
                    }
                }
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, duplex};

    use super::*;

    struct Script {
        frames: Vec<Vec<u8>>,
        close: Option<Value>,
    }

    fn frame(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut v = channel.to_le_bytes().to_vec();
        v.push(kind);
        v.extend((payload.len() as u32).to_le_bytes());
        v.extend(payload);
        v
    }

    fn fake_ssh(
        scripts: Vec<Script>,
    ) -> impl Fn(String) -> Pin<Box<dyn Future<Output = herdr::Result<herdr::Conn>> + Send>> {
        let scripts = Arc::new(Mutex::new(
            scripts.into_iter().map(Some).collect::<Vec<_>>(),
        ));
        let n = Arc::new(AtomicUsize::new(0));
        move |_host| {
            let script = scripts
                .lock()
                .unwrap()
                .get_mut(n.fetch_add(1, Ordering::SeqCst))
                .and_then(Option::take);
            Box::pin(async move {
                let Some(script) = script else {
                    return Err(herdr::Error::Closed);
                };
                let (mac_r, mut core_w) = duplex(1 << 20);
                let (core_r, mac_w) = duplex(1 << 20);
                tokio::spawn(async move {
                    let mut r = tokio::io::BufReader::new(core_r);
                    let mut line = String::new();
                    r.read_line(&mut line).await.unwrap();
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
                        let mut p =
                            vec![0u8; u32::from_le_bytes([h[5], h[6], h[7], h[8]]) as usize];
                        r.read_exact(&mut p).await.unwrap();
                        if h[4] != 0 || h[0] != 0 {
                            continue;
                        }
                        let msg: Value = serde_json::from_slice(&p).unwrap();
                        let result = match msg["method"].as_str() {
                            Some("terminal.attach") => json!({"channel":5}),
                            _ => json!({"address":"c1","pid":42,"state":"live"}),
                        };
                        let reply = json!({"jsonrpc":"2.0","id":msg["id"],"result":result});
                        core_w
                            .write_all(&frame(0, 0, reply.to_string().as_bytes()))
                            .await
                            .unwrap();
                        if msg["method"] == "terminal.attach" {
                            for f in &script.frames {
                                core_w.write_all(&frame(5, 0, f)).await.unwrap();
                            }
                            match &script.close {
                                None => return,
                                Some(reason) => core_w
                                    .write_all(&frame(5, 2, reason.to_string().as_bytes()))
                                    .await
                                    .unwrap(),
                            }
                        }
                    }
                });
                herdr::Conn::over(mac_r, mac_w, Duration::from_secs(5)).await
            })
        }
    }

    fn ticks(range: std::ops::RangeInclusive<u32>) -> Vec<u8> {
        range
            .flat_map(|n| format!("tick {n}\r\n").into_bytes())
            .collect()
    }

    fn launch(machine: &str) -> SpawnParams {
        SpawnParams {
            cwd: "/srv/work".into(),
            command: Some(vec!["sh".into()]),
            env: BTreeMap::new(),
            unset: Vec::new(),
            cols: 100,
            rows: 30,
            machine: Some(machine.into()),
        }
    }

    async fn output(mut spawned: Spawned) -> String {
        let mut text = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(out) = spawned.output.next().await {
                if let Output::Bytes { bytes, .. } = out {
                    text.extend_from_slice(&bytes);
                }
            }
        })
        .await
        .expect("the output ends");
        String::from_utf8(text).unwrap()
    }

    #[tokio::test]
    async fn mc14_gap_filled_from_history_without_duplicate_lines() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        crate::identity::skip_probe(&terminals.shared, "box");
        terminals.remotes = Arc::new(Remotes::with(fake_ssh(vec![
            Script {
                frames: vec![ticks(1..=10)],
                close: None,
            },
            Script {
                frames: vec![ticks(8..=20)],
                close: Some(json!({"exit_code":0})),
            },
        ])));
        let spawned = terminals.spawn(launch("box")).await.unwrap();
        let text = output(spawned).await;
        assert_eq!(text.as_bytes(), ticks(1..=20));
        assert!(terminals.machine_reachability()["box"]);
    }

    #[tokio::test]
    async fn mc15_a_machine_that_does_not_answer_is_unreachable_until_it_does() {
        let remotes = Remotes::with(fake_ssh(vec![]));
        assert!(remotes.conn("box", "box").await.is_err());
        assert!(!remotes.reachability()["box"]);
        let remotes = Remotes::with(fake_ssh(vec![Script {
            frames: vec![],
            close: None,
        }]));
        remotes.conn("box", "box").await.unwrap();
        assert!(remotes.reachability()["box"]);
    }

    #[tokio::test]
    async fn mc33_load_counts_live_terminals_and_marks_the_silent_machine() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        crate::identity::skip_probe(&terminals.shared, "up");
        let up = fake_ssh(vec![
            Script {
                frames: vec![],
                close: None,
            },
            Script {
                frames: vec![],
                close: None,
            },
        ]);
        terminals.remotes = Arc::new(Remotes::with(move |host| {
            if host == "down" {
                Box::pin(async { Err(herdr::Error::Closed) })
            } else {
                up(host)
            }
        }));
        terminals.spawn(launch("up")).await.unwrap();
        let load = terminals
            .load_among(vec![
                ("up".into(), "up".into()),
                ("down".into(), "down".into()),
            ])
            .await
            .unwrap();
        assert_eq!(load.mac, 0);
        assert_eq!(
            load.machines,
            vec![("up".to_owned(), Some(1)), ("down".to_owned(), None)]
        );
    }

    fn local_core(machines: Value) -> herdr::Conn {
        let (mac_r, mut core_w) = duplex(1 << 20);
        let (core_r, mac_w) = duplex(1 << 20);
        tokio::spawn(async move {
            let mut r = tokio::io::BufReader::new(core_r);
            let mut line = String::new();
            r.read_line(&mut line).await.unwrap();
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
                let reply = json!({"jsonrpc":"2.0","id":msg["id"],"result":{"machines":machines}});
                core_w
                    .write_all(&frame(0, 0, reply.to_string().as_bytes()))
                    .await
                    .unwrap();
            }
        });
        let conn = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(herdr::Conn::over(
                mac_r,
                mac_w,
                Duration::from_secs(5),
            ))
        });
        conn.unwrap()
    }

    async fn dialled(listed: Value, machines: &[&str]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        *terminals.core.lock().await = Some(Arc::new(local_core(listed)));
        let hosts = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&hosts);
        terminals.remotes = Arc::new(Remotes::with(move |host| {
            seen.lock().unwrap().push(host);
            Box::pin(async { Err(herdr::Error::Closed) })
        }));
        for machine in machines {
            let _ = terminals.spawn(launch(machine)).await;
        }
        let mut guard = hosts.lock().unwrap();
        std::mem::take(&mut *guard)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mc77_terminal_connection_reaches_a_machine_by_its_target() {
        let listed =
            json!([{"name": "box", "state": "ready", "target": "box.example.test", "via": false}]);
        assert_eq!(dialled(listed, &["box"]).await, ["box.example.test"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mc77_a_machine_added_by_alias_is_dialled_by_that_name() {
        let listed = json!([
            {"name": "box", "state": "ready", "target": "box", "via": false},
            {"name": "far", "state": "ready", "target": "ssh-wrap far", "via": true},
        ]);
        assert_eq!(dialled(listed, &["box", "far"]).await, ["box", "far"]);
    }

    #[tokio::test]
    async fn mc33_pick_made_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let script = || Script {
            frames: vec![],
            close: None,
        };
        terminals.remotes = Arc::new(Remotes::with(fake_ssh(vec![script(), script(), script()])));
        terminals.spawn(launch("one")).await.unwrap();
        let before = terminals
            .load_among(vec![("one".into(), "one".into())])
            .await
            .unwrap();
        let after = terminals
            .load_among(vec![
                ("one".into(), "one".into()),
                ("two".into(), "two".into()),
            ])
            .await
            .unwrap();
        assert_ne!(before.machines, after.machines);
        let table = terminals.shared.table().unwrap();
        assert!(
            table
                .values()
                .all(|e| e.handle.as_ref().and_then(|h| h.machine.as_deref()) == Some("one"))
        );
    }

    #[tokio::test]
    async fn mc35_machine_loss_raises_no_alert() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        crate::identity::skip_probe(&terminals.shared, "box");
        terminals.remotes = Arc::new(Remotes::with(fake_ssh(vec![Script {
            frames: vec![ticks(1..=3)],
            close: None,
        }])));
        let mut spawned = terminals.spawn(launch("box")).await.unwrap();
        let mut reach = terminals.remotes.reach.subscribe();
        tokio::time::timeout(
            Duration::from_secs(10),
            reach.wait_for(|all| all.get("box") == Some(&false)),
        )
        .await
        .expect("the lost bridge marks the Machine unreachable")
        .unwrap();
        let heard = tokio::time::timeout(Duration::from_millis(500), spawned.events.recv()).await;
        assert!(heard.is_err(), "a lost bridge raised {heard:?}");
    }

    #[tokio::test]
    async fn mc34_unreachable_override_is_coded_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        terminals.remotes = Arc::new(Remotes::with(|_| {
            Box::pin(async { Err(herdr::Error::Closed) })
        }));
        let err = terminals.require_reachable("down").await.unwrap_err();
        assert_eq!(err.code, rpc::code::CONFLICT);
    }

    #[tokio::test]
    async fn mc13_a_machine_name_cannot_pass_for_an_ssh_option() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        for name in ["-oProxyCommand=x", "a b", ""] {
            assert!(terminals.spawn(launch(name)).await.is_err(), "{name:?}");
        }
    }
}
