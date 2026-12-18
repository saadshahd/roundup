#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::{BOUND, Run};
use rpc::Client;
use serde_json::{Value, json};
use std::time::Duration;

fn typed(screen: &str) -> String {
    let bytes: Vec<u8> = screen
        .lines()
        .filter_map(|line| line.trim().strip_prefix("BYTE:"))
        .filter_map(|hex| u8::from_str_radix(hex.trim(), 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

struct Scene {
    run: Run,
    door: String,
    worker: Client,
    door_client: Client,
}

async fn identified(run: &Run, id: &str) -> Client {
    let client = Client::connect(&run.daemon.socket).await.unwrap();
    client
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":id,"parent":null}}),
        )
        .await
        .unwrap();
    client
}

async fn scene() -> Scene {
    scene_with("it is migrated", None).await
}

async fn scene_with(done: &str, pin: Option<Value>) -> Scene {
    let mut run = Run::start().await;
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,"pin":pin,
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":done,"limits":[]}}),
        )
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    let workstream = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"door","parent":null,"order":{"kind":"work","ask":"Wait for updates","limits":[]}}),
        )
        .await
        .unwrap();
    let door = run
        .user
        .request("rail.startDoor", json!({"id":workstream["id"]}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::timeout(BOUND, async {
        while !run.screen().await.contains("READY") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let worker = identified(&run, &run.child).await;
    let door_client = identified(&run, &door).await;
    Scene {
        run,
        door,
        worker,
        door_client,
    }
}

impl Scene {
    async fn ask(&self, body: &str) -> u64 {
        self.worker
            .request(
                "message.send",
                json!({"to":self.door,"kind":"question","body":body}),
            )
            .await
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    }

    fn hold_replies(&self) {
        let sessions = self.run.dir.path().join("config/sessions");
        if let Ok(entries) = std::fs::read_dir(sessions) {
            entries.for_each(|f| std::fs::remove_file(f.unwrap().path()).unwrap());
        }
    }

    async fn reply(&self, to: u64, body: &str) -> u64 {
        self.door_client
            .request(
                "message.send",
                json!({"to":self.run.child,"kind":"note","body":body,"replyTo":to}),
            )
            .await
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    }

    async fn failed_reply(&self, to: u64) -> u64 {
        let id = self
            .run
            .user
            .request(
                "message.send",
                json!({"to":self.run.child,"kind":"note","body":"Blue","replyTo":to}),
            )
            .await
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        self.run
            .user
            .request("message.drop", json!({"id": id}))
            .await
            .unwrap();
        id
    }

    async fn status(&self, id: u64) -> Value {
        let listed = self
            .run
            .user
            .request("message.list", json!({}))
            .await
            .unwrap();
        listed
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .unwrap()["status"]
            .clone()
    }

    async fn delivered(&self, id: u64) {
        tokio::time::timeout(BOUND, async {
            while self.status(id).await != "delivered" {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    async fn end_with_note(&self) {
        self.end_with_note_text("Next step: carry on").await;
    }

    async fn end_with_note_text(&self, text: &str) {
        self.run
            .user
            .request("agent.stop", json!({"id": self.run.child}))
            .await
            .unwrap();
        self.run
            .user
            .request(
                "pad.create",
                json!({"name": format!("note-{}", self.run.child), "text": text}),
            )
            .await
            .unwrap();
    }

    async fn successor_prompt(&self) -> String {
        let node = self
            .run
            .user
            .request("agent.pickUp", json!({"id": self.run.child}))
            .await
            .unwrap();
        self.run
            .user
            .request("agent.spawnPrompt", json!({"id": node["id"]}))
            .await
            .unwrap()["prompt"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn stop_over_threshold(&self) {
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id":self.run.child,"attempt":self.run.attempt,"payload":{
                    "hook_event_name":"Stop","usage":{"input_tokens":125000}}}),
            )
            .await
            .unwrap();
    }

    async fn screen_has_note_ask(&self) -> bool {
        let pad = format!("note-{}", self.run.child);
        typed(&self.run.screen().await).contains(&pad)
    }

    async fn finished(&self) -> Value {
        let rail = self.rail().await;
        let worker = rail.iter().find(|n| n["id"] == self.run.child).unwrap();
        match worker["status"]["kind"] == "idle" {
            true => worker["status"]["finished"].clone(),
            false => Value::Null,
        }
    }

    async fn rail(&self) -> Vec<Value> {
        self.run
            .user
            .request("rail.tree", ())
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .clone()
    }
}

#[tokio::test]
async fn ho3_the_successor_prompt_lists_earlier_questions_with_their_answers() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    let r = s.reply(q, "Blue, settled").await;
    s.delivered(r).await;
    s.end_with_note().await;
    let p = s.successor_prompt().await;
    assert!(p.contains("Next step: carry on"), "{p}");
    assert!(p.contains("Which picker colour?"), "{p}");
    assert!(p.contains("Blue, settled"), "{p}");
    assert!(
        p.find("Which picker colour?") < p.find("Blue, settled"),
        "{p}"
    );
    assert!(!p.contains("never read"), "{p}");
}

#[tokio::test]
async fn ho3_an_unread_reply_is_listed_once() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    s.hold_replies();
    s.reply(q, "Blue, unread").await;
    s.end_with_note().await;
    let p = s.successor_prompt().await;
    assert!(p.contains("Which picker colour?"), "{p}");
    assert_eq!(p.matches("Blue, unread").count(), 1, "{p}");
    assert!(p.contains("never read"), "{p}");
}

#[tokio::test]
async fn ho3_the_cut_drops_the_oldest_questions_first() {
    let s = scene().await;
    for n in 0..6 {
        s.ask(&format!("Q{n}-{}", "x".repeat(2500))).await;
    }
    s.end_with_note().await;
    let p = s.successor_prompt().await;
    assert!(p.contains("Q5-"), "{p}");
    assert!(!p.contains("Q0-"), "{}", &p[..200]);
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
    assert!(p.len() < 36 * 1024, "{}", p.len());
}

#[tokio::test]
async fn ho4_a_job_with_an_unread_reply_is_not_handed_off() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    s.hold_replies();
    s.reply(q, "Blue").await;
    let before = s.rail().await.len();
    s.stop_over_threshold().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!s.screen_has_note_ask().await);
    let rail = s.rail().await;
    assert_eq!(rail.len(), before);
    assert!(rail.iter().any(|n| n["id"] == s.run.child));
}

#[tokio::test]
async fn ho4_call_it_a_day_skips_a_job_waiting_for_a_reply() {
    let s = scene().await;
    s.ask("Which picker colour?").await;
    let day = s
        .run
        .user
        .request("agent.callItADay", json!({"scope":"project"}))
        .await
        .unwrap();
    let asked = day["asked"].as_array().unwrap();
    assert!(!asked.iter().any(|id| *id == s.run.child), "{day}");
    assert!(!asked.is_empty(), "{day}");
    assert!(s.rail().await.iter().any(|n| n["id"] == s.run.child));
}

#[tokio::test]
async fn ho4_a_read_reply_lets_the_hand_off_run() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    let before = s.finished().await;
    let r = s.reply(q, "Blue").await;
    s.delivered(r).await;
    tokio::time::timeout(BOUND, async {
        while matches!(s.finished().await, Value::Null) || s.finished().await == before {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    s.stop_over_threshold().await;
    tokio::time::timeout(BOUND, async {
        while !s.screen_has_note_ask().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ho5_a_question_to_a_non_door_peer_does_not_hold_the_job() {
    let s = scene().await;
    let peer = s
        .run
        .user
        .request(
            "agent.spawn",
            json!({"name":"peer","cwd":s.run.dir.path(),"parent":s.door}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    s.worker
        .request(
            "message.send",
            json!({"to":peer,"kind":"question","body":"Which colour?"}),
        )
        .await
        .unwrap();
    s.stop_over_threshold().await;
    tokio::time::timeout(BOUND, async {
        while !s.screen_has_note_ask().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ho6_a_full_note_still_names_the_pad_for_the_questions() {
    let s = scene().await;
    s.ask("Which picker colour?").await;
    s.run
        .user
        .request("agent.stop", json!({"id": s.run.child}))
        .await
        .unwrap();
    s.run
        .user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", s.run.child), "text": "n".repeat(32 * 1024)}),
        )
        .await
        .unwrap();
    let p = s.successor_prompt().await;
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
    assert!(!p.contains("Which picker colour?"), "{p}");
    assert!(p.len() < 36 * 1024, "{}", p.len());
}

#[tokio::test]
async fn ho5_a_conflict_failed_reply_lets_the_hand_off_run() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    s.hold_replies();
    let r = s.failed_reply(q).await;
    assert_eq!(s.status(r).await, "dropped");
    s.stop_over_threshold().await;
    tokio::time::timeout(BOUND, async {
        while !s.screen_has_note_ask().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ho5_call_it_a_day_stops_a_job_whose_reply_failed() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    s.hold_replies();
    s.failed_reply(q).await;
    let day = s
        .run
        .user
        .request("agent.callItADay", json!({"scope":"project"}))
        .await
        .unwrap();
    let asked = day["asked"].as_array().unwrap();
    assert!(asked.iter().any(|id| *id == s.run.child), "{day}");
}

impl Scene {
    async fn stop(&self) {
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id":self.run.child,"attempt":self.run.attempt,"payload":{"hook_event_name":"Stop"}}),
            )
            .await
            .unwrap();
    }

    async fn kind(&self) -> String {
        let rail = self.rail().await;
        let worker = rail.iter().find(|n| n["id"] == self.run.child).unwrap();
        worker["status"]["kind"].as_str().unwrap().to_owned()
    }

    async fn blocked_with_label(&self, wanted: &str) {
        tokio::time::timeout(BOUND, async {
            loop {
                let rail = self.rail().await;
                let worker = rail.iter().find(|n| n["id"] == self.run.child).unwrap();
                if worker["status"]["label"] == wanted && worker["status"]["kind"] == "blocked" {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("label never became {wanted}"));
    }

    async fn kind_becomes(&self, wanted: &str) {
        tokio::time::timeout(BOUND, async {
            while self.kind().await != wanted {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("kind never became {wanted}"));
    }
}

#[tokio::test]
async fn ho7_an_idle_job_with_an_open_question_to_its_door_is_blocked_not_done() {
    let s = scene().await;
    let before = s.rail().await.len();
    s.ask("Which picker colour?").await;
    s.hold_replies();
    s.stop().await;
    s.kind_becomes("blocked").await;
    assert_eq!(s.kind().await, "blocked");
    assert_eq!(s.rail().await.len(), before);
}

#[tokio::test]
async fn ho7_the_door_reply_reaches_the_job_that_asked() {
    let s = scene().await;
    let before = s.rail().await.len();
    let q = s.ask("Which picker colour?").await;
    s.stop().await;
    s.kind_becomes("blocked").await;
    let r = s.reply(q, "Blue").await;
    s.delivered(r).await;
    assert_eq!(s.rail().await.len(), before);
}

#[tokio::test]
async fn ho7_a_read_reply_lets_the_job_be_done() {
    let s = scene().await;
    let q = s.ask("Which picker colour?").await;
    s.stop().await;
    s.kind_becomes("blocked").await;
    let r = s.reply(q, "Blue").await;
    s.delivered(r).await;
    s.stop().await;
    s.kind_becomes("idle").await;
}

#[tokio::test]
async fn ho7_a_question_to_a_non_door_peer_leaves_the_job_done() {
    let s = scene().await;
    let peer = s
        .run
        .user
        .request(
            "agent.spawn",
            json!({"name":"peer","cwd":s.run.dir.path(),"parent":s.door}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    s.worker
        .request(
            "message.send",
            json!({"to":peer,"kind":"question","body":"Which colour?"}),
        )
        .await
        .unwrap();
    s.stop().await;
    s.blocked_with_label("waits on peer").await;
}

#[tokio::test]
async fn ho8_an_oversize_successor_prompt_is_cut_and_names_the_pad() {
    let s = scene().await;
    s.end_with_note_text(&"n".repeat(20_000)).await;
    let p = s.successor_prompt().await;
    assert!(p.len() <= 8192, "{}", p.len());
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
    assert!(p.starts_with("You pick up work"), "{p}");
}

#[tokio::test]
async fn ho8_a_prompt_within_the_limit_is_written_unchanged() {
    let s = scene().await;
    s.end_with_note_text("Next step: carry on").await;
    let p = s.successor_prompt().await;
    assert!(p.contains("Next step: carry on"), "{p}");
    assert!(!p.contains("is cut here"), "{p}");
}

#[tokio::test]
async fn ho8_a_multibyte_note_is_cut_at_a_character_boundary() {
    let s = scene().await;
    s.end_with_note_text(&"é".repeat(20_000)).await;
    let p = s.successor_prompt().await;
    assert!(p.len() <= 8192, "{}", p.len());
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
}

#[tokio::test]
async fn ho9_a_huge_ask_with_a_pin_line_stays_within_the_limit() {
    let pin = json!({"facts":["one","two"],"draft":"d"});
    let s = scene_with(&"a".repeat(7_700), Some(pin)).await;
    s.end_with_note_text(&"n".repeat(20_000)).await;
    let p = s.successor_prompt().await;
    assert!(p.len() <= 8192, "{}", p.len());
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
}

#[tokio::test]
async fn ho9_a_larger_context_wrapper_stays_within_the_limit() {
    let s = scene_with(&"é".repeat(3_900), None).await;
    s.end_with_note_text(&"é".repeat(20_000)).await;
    s.ask(&"q".repeat(4_000)).await;
    let p = s.successor_prompt().await;
    assert!(p.len() <= 8192, "{}", p.len());
    assert!(p.contains(&format!("Pad `note-{}`", s.run.child)), "{p}");
}
