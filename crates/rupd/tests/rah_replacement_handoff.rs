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

struct Scene {
    run: Run,
    door: String,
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

async fn scene(ask: &str) -> Scene {
    let mut run = Run::start().await;
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Migrate","ask":ask,"done":"it is migrated","limits":[]}}),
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
    let door_client = identified(&run, &door).await;
    Scene {
        run,
        door,
        door_client,
    }
}

impl Scene {
    async fn pend_from_door(&self, body: &str) -> u64 {
        let sessions = self.run.dir.path().join("config/sessions");
        if let Ok(entries) = std::fs::read_dir(sessions) {
            entries.for_each(|f| std::fs::remove_file(f.unwrap().path()).unwrap());
        }
        let sent = self
            .door_client
            .request(
                "message.send",
                json!({"to":self.run.child,"kind":"note","body":body}),
            )
            .await
            .unwrap();
        assert_eq!(sent["status"], "pending", "{sent}");
        sent["id"].as_u64().unwrap()
    }

    async fn stop_with_note(&self, note: &str) {
        self.run
            .user
            .request("agent.stop", json!({"id": self.run.child}))
            .await
            .unwrap();
        self.run
            .user
            .request(
                "pad.create",
                json!({"name": format!("note-{}", self.run.child), "text": note}),
            )
            .await
            .unwrap();
    }

    async fn replace(&self) -> Value {
        self.run
            .user
            .request("agent.pickUp", json!({"id": self.run.child}))
            .await
            .unwrap()
    }

    async fn prompt_of(&self, id: &Value) -> String {
        self.run
            .user
            .request("agent.spawnPrompt", json!({"id": id}))
            .await
            .unwrap()["prompt"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn door_returns(&self) -> Vec<String> {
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
            .filter(|m| m["to"] == self.door.as_str())
            .filter_map(|m| m["body"].as_str())
            .filter(|b| b.starts_with("[return]"))
            .map(str::to_owned)
            .collect()
    }

    async fn the_return_note(&self) -> String {
        tokio::time::timeout(BOUND, async {
            loop {
                if let Some(note) = self.door_returns().await.pop() {
                    return note;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn rah1_a_resumed_agents_pending_messages_ride_to_its_replacement() {
    let s = scene("migrate the data").await;
    s.pend_from_door("Use the blue picker").await;
    s.stop_with_note("Next step: carry on").await;
    let b = s.replace().await;
    let p = s.prompt_of(&b["id"]).await;
    assert!(p.contains("Use the blue picker"), "{p}");
    assert_eq!(p.matches("Use the blue picker").count(), 1, "{p}");
}

#[tokio::test]
async fn rah1_the_return_note_names_the_replacement() {
    let s = scene("migrate the data").await;
    let id = s.pend_from_door("Use the blue picker").await;
    s.stop_with_note("Next step: carry on").await;
    let b = s.replace().await;
    let note = s.the_return_note().await;
    let name = b["name"].as_str().unwrap();
    assert!(note.contains(&format!("#{id}")), "{note}");
    assert!(note.ends_with(&format!("moved to {name}")), "{note}");
    assert!(!note.contains("never reached"), "{note}");
}

#[tokio::test]
async fn rah1_no_replacement_keeps_the_never_reached_note() {
    let s = scene("migrate the data").await;
    let id = s.pend_from_door("Use the blue picker").await;
    s.run
        .user
        .request("agent.stop", json!({"id": s.run.child}))
        .await
        .unwrap();
    s.run
        .user
        .request("rail.remove", json!({"id": s.run.child}))
        .await
        .unwrap();
    let note = s.the_return_note().await;
    assert!(note.contains(&format!("#{id} never reached")), "{note}");
    assert!(!note.contains("moved to"), "{note}");
}

#[tokio::test]
async fn rah3_a_two_kilobyte_prompt_to_a_resumed_replacement_is_delivered() {
    let s = scene("Migrate it").await;
    s.stop_with_note(&format!("Next step: {}", "a".repeat(2_000)))
        .await;
    let b = s.replace().await;
    let p = s.prompt_of(&b["id"]).await;
    assert!(p.len() <= 8192, "{}", p.len());
    let delivered = tokio::time::timeout(BOUND, async {
        loop {
            let instructions = s
                .run
                .user
                .request("agent.instructions", json!({"id": b["id"]}))
                .await
                .unwrap();
            if instructions["deliveries"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["state"] == "submitted")
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(delivered.is_ok(), "never submitted");
}
