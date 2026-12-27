use crate::in_process;
use in_process::Served;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use rpc::{Client, OutputFrame};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

const COUNTS: &str = "seq 1 200; while read line; do echo \"got $line\"; done\n";

struct Viewer {
    client: Client,
    frames: Receiver<OutputFrame>,
}

impl Viewer {
    async fn open(project: &std::path::Path) -> Self {
        let mut client = Client::connect(&project.join("rupd.sock")).await.unwrap();
        let frames = client.take_output().unwrap();
        Self { client, frames }
    }

    async fn until(&mut self, shown: impl Fn(&str) -> bool) -> String {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let OutputFrame::Bytes(frame) = self.frames.recv().await.unwrap() else {
                    panic!("a view has no gap")
                };
                let bytes = STANDARD.decode(frame.data).unwrap();
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if shown(&text) {
                    return text;
                }
            }
        })
        .await
        .expect("the frame arrives")
    }

    async fn refused(&self, method: &str, params: Value) -> String {
        let refused = self.client.request(method, params).await;
        refused.expect_err(method).to_string()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oe5_a_scroll_moves_only_the_view_of_its_own_connection() {
    let dir = tempfile::tempdir().unwrap();
    let served = Served::start(dir.path(), COUNTS, || 1).await;
    let node = served
        .call("agent.spawn", json!({"name":"counts","cwd":dir.path()}))
        .await;
    let id = node["terminal_id"].clone();
    let mut scrolled = Viewer::open(dir.path()).await;
    let mut following = Viewer::open(dir.path()).await;
    for viewer in [&scrolled, &following] {
        let place = json!({"id":id,"line":3});
        let early = viewer.refused("terminal.scroll", place).await;
        assert!(early.contains("no view of terminal"), "{early}");
        let started = viewer
            .client
            .request("terminal.output", json!({"id":id,"view":true}))
            .await
            .unwrap();
        assert_eq!(started["offset"], 0);
    }
    following.until(|frame| frame.contains("200")).await;
    scrolled.until(|frame| frame.contains("200")).await;

    let place = json!({"id":id,"line":49});
    let moved = scrolled.client.request("terminal.scroll", place).await;
    assert_eq!(moved.unwrap(), Value::Null);
    let frame = scrolled.until(|frame| frame.contains(";49;")).await;
    assert!(frame.contains("\x1b[1;1H\x1b[K50\x1b["), "{frame:?}");

    let typed = json!({"id":id,"data":STANDARD.encode("word\n")});
    served.call("terminal.write", typed).await;
    let live = following.until(|frame| frame.contains("got word")).await;
    assert!(!live.contains(";49;"), "{live:?}");

    let range = json!({"id":id,"from":{"line":49,"col":0},"to":{"line":50,"col":9}});
    let read = served.call("terminal.text", range).await;
    assert_eq!(read["text"], "50\n51");
    let turns = served.call("terminal.turns", json!({"id":id})).await;
    assert_eq!(turns, json!([]));

    let mut late = Viewer::open(dir.path()).await;
    let started = late
        .client
        .request("terminal.output", json!({"id":id,"view":true,"line":49}));
    started.await.unwrap();
    let first = late.until(|_| true).await;
    assert!(first.contains("\x1b[1;1H\x1b[K50\x1b["), "{first:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oe6_scroll_and_text_refuse_an_agent_as_output_does() {
    let dir = tempfile::tempdir().unwrap();
    let served = Served::start(dir.path(), COUNTS, || 1).await;
    let node = served
        .call("agent.spawn", json!({"name":"counts","cwd":dir.path()}))
        .await;
    let mut client = served.as_agent(node["id"].as_str().unwrap()).await;
    let frames = client.take_output().unwrap();
    let viewer = Viewer { client, frames };
    let id = &node["terminal_id"];
    let at = json!({"line":0,"col":0});
    let output = viewer
        .refused("terminal.output", json!({"id":id,"view":true}))
        .await;
    assert!(output.contains("may not use its own Terminal"), "{output}");
    let scroll = json!({"id":id,"line":0});
    assert_eq!(viewer.refused("terminal.scroll", scroll).await, output);
    let text = json!({"id":id,"from":at,"to":at});
    assert_eq!(viewer.refused("terminal.text", text).await, output);
    let turns = json!({"id":id});
    assert_eq!(viewer.refused("terminal.turns", turns).await, output);
}
