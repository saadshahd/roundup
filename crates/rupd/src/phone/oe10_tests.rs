use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;

use super::desk_tests::Quiet;
use super::hub::{Hub, Link, View};

#[derive(Clone, Default)]
struct Numbered {
    drawn: Arc<AtomicU64>,
    live: Arc<AtomicUsize>,
}

struct Counted(Numbered);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl View for Counted {
    async fn next(&mut self) -> Option<Arc<[u8]>> {
        let number = self.0.drawn.fetch_add(1, Ordering::SeqCst);
        Some(number.to_string().into_bytes().into())
    }
}

impl Numbered {
    fn show(&self, hub: &Hub, phone: u32) {
        self.drawn.store(0, Ordering::SeqCst);
        self.live.fetch_add(1, Ordering::SeqCst);
        hub.show(phone, "t", Box::new(Counted(self.clone())));
    }

    async fn ends(&self) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.live.load(Ordering::SeqCst) > 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("a view is still open");
    }
}

async fn numbers(link: &mut Link, count: usize) -> Vec<u64> {
    let mut seen = Vec::new();
    while seen.len() < count {
        let frame = link.next().await.unwrap();
        seen.extend(std::str::from_utf8(&frame).unwrap().parse::<u64>());
    }
    seen
}

#[tokio::test]
async fn oe10_a_slow_phone_misses_no_frame_and_one_that_left_keeps_no_view() {
    let source = Numbered::default();
    let hub = Hub::new(Arc::new(Quiet::default()), Arc::new(Quiet::default()));
    let mut link = hub.connect_as(1);
    source.show(&hub, 1);
    for _ in 0..200 {
        hub.list_changed(&serde_json::json!({"id": "a"}));
        tokio::task::yield_now().await;
    }
    assert_eq!(
        source.drawn.load(Ordering::SeqCst),
        1,
        "no frame is drawn before the phone took the last one"
    );
    assert_eq!(
        numbers(&mut link, 100).await,
        (0..100).collect::<Vec<u64>>()
    );

    let mut again = hub.connect_as(1);
    source.ends().await;
    source.show(&hub, 1);
    assert_eq!(numbers(&mut again, 1).await, [0], "a reconnect starts over");
    drop(link);
    assert_eq!(source.live.load(Ordering::SeqCst), 1);
    drop(again);
    source.ends().await;
}

#[cfg(feature = "ghostty-vt")]
mod drawn {
    use super::*;
    use crate::phone::access::{Access, Clock};
    use crate::phone::desk::{Desk, Others as _, Seam};
    use crate::phone::desk_tests::node;
    use crate::phone::peers::{Entry, Peers};
    use crate::phone::wire::{Frames, Output14};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use contracts::agent::RailNode;
    use contracts::terminal::Snapshot;
    use rpc::RpcError;
    use terminal::Terminals;

    struct Shown(Arc<Terminals>, String);

    #[async_trait]
    impl Seam for Shown {
        async fn view(&self, terminal: &str) -> Result<Box<dyn View>, RpcError> {
            Ok(Box::new(self.0.subscribe_view(terminal, None)?))
        }

        async fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
            let mut node = serde_json::to_value(node("a", "needs-you", 1, "1")).unwrap();
            node["terminal_id"] = self.1.clone().into();
            Ok(vec![serde_json::from_value(node).unwrap()])
        }

        async fn write(&self, _: &str, _: &[u8]) -> Result<(), RpcError> {
            Ok(())
        }

        async fn size(&self, terminal: &str) -> Result<(u16, u16), RpcError> {
            let snapshot = self.0.snapshot(terminal)?;
            Ok((snapshot.cols, snapshot.rows))
        }

        async fn resize(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), RpcError> {
            self.0.resize_read_only(terminal, cols, rows)
        }

        async fn snapshot(&self, terminal: &str) -> Result<Snapshot, RpcError> {
            self.0.snapshot(terminal)
        }

        async fn start(&self, _: &str) -> Result<RailNode, RpcError> {
            Err(RpcError::internal("no start"))
        }
    }

    fn terminals(dir: &std::path::Path) -> (Arc<Terminals>, String) {
        let terminals = Terminals::open(dir, rpc::Bus::new()).unwrap();
        let id = terminals.open_read_only("oe10", 120, 40).unwrap();
        terminals.append(&id, b"before\r\n").unwrap();
        (Arc::new(terminals), id)
    }

    async fn until(link: &mut Link, wanted: &str) -> String {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let frame = link.next().await.unwrap();
                let (_, data) = std::str::from_utf8(&frame)
                    .unwrap()
                    .split_once("data: ")
                    .unwrap();
                let event: serde_json::Value = serde_json::from_str(data).unwrap();
                let bytes = STANDARD.decode(event["data"].as_str().unwrap()).unwrap();
                let text = String::from_utf8(bytes).unwrap();
                if text.contains(wanted) {
                    return text;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no frame has {wanted:?}"))
    }

    #[tokio::test]
    async fn oe10_two_phones_draw_one_terminal_from_views_only_while_the_setting_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let (terminals, id) = terminals(dir.path());
        let setting = dir.path().join("setting");
        let source = Output14(
            Arc::clone(&terminals),
            Peers::new(dir.path(), None),
            setting.clone(),
        );
        let hub = Hub::new(Arc::new(Frames), Arc::new(source));
        let desk = Desk::new(
            "Home",
            Arc::new(Shown(Arc::clone(&terminals), id.clone())),
            Arc::clone(&hub),
            Arc::new(Access::new(Clock::new())),
            Arc::new(|_| false),
        );
        let size = || {
            let shown = terminals.snapshot(&id).unwrap();
            (shown.cols, shown.rows)
        };
        let mut first = hub.connect_as(1);
        let mut second = hub.connect_as(2);

        desk.open(1, "a", 40, 20).await.unwrap();
        assert!(!until(&mut first, "before").await.contains("\x1b]7502"));
        terminals.append(&id, b"raw").unwrap();
        assert_eq!(until(&mut first, "raw").await, "raw");
        desk.close(1).await;
        assert_eq!(size(), (120, 40));

        std::fs::write(&setting, b"").unwrap();
        desk.open(1, "a", 40, 20).await.unwrap();
        let whole = until(&mut first, "before").await;
        assert!(
            whole.starts_with("\x1b[?2026h\x1b]7502;40;20;"),
            "{whole:?}"
        );
        desk.open(2, "a", 30, 10).await.unwrap();
        until(&mut second, "]7502;30;10;").await;
        until(&mut first, "]7502;30;10;").await;
        terminals.append(&id, b"both").unwrap();
        until(&mut second, "both").await;
        until(&mut first, "both").await;
        desk.close(2).await;
        until(&mut first, "]7502;40;20;").await;
        desk.close(1).await;
        assert_eq!(size(), (120, 40), "the App's size returns");
    }

    #[tokio::test]
    async fn oe10_a_phone_draws_another_projects_terminal_from_a_view() {
        let dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let (daemon, _watchers) = crate::Daemon::open(dir.path()).unwrap();
        let id = daemon.terminals.open_read_only("oe10", 40, 20).unwrap();
        daemon.terminals.append(&id, b"elsewhere").unwrap();
        let socket = dir.path().join("rupd.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(crate::connection::accept(listener, Arc::new(daemon)));
        let other = Peers::new(
            home.path(),
            Some(Entry {
                project: "Other".into(),
                cwd: dir.path().into(),
                socket,
                hidden: dir.path().join("none"),
            }),
        );
        other.register().unwrap();
        let (local, same) = terminals(home.path());
        assert_eq!(id, same, "every Daemon numbers its Terminals from 1");
        let peers = Peers::new(home.path(), None);
        let seam = peers.projects().remove(0).seam;
        let source = Output14(local, peers, home.path().into());
        let hub = Hub::new(Arc::new(Frames), Arc::new(source));
        let mut link = hub.connect_as(1);
        hub.show(1, &id, seam.view(&id).await.unwrap());
        let whole = until(&mut link, "elsewhere").await;
        assert!(
            whole.starts_with("\x1b[?2026h\x1b]7502;40;20;"),
            "{whole:?}"
        );
        assert!(seam.view("0").await.is_err());
    }
}
