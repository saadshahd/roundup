#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use contracts::{EventData, Kind};
use rpc::Client;
use serde_json::{Value, json};

const BOUND: std::time::Duration = std::time::Duration::from_secs(30);

const ASKS: &str = "Which branch should I use?";
const START_HOOKS: u64 = 2;
const TURN_HOOKS: u64 = 2;

struct Agent {
    id: String,
    name: String,
    attempt: Value,
    client: Client,
}

struct Team {
    run: Run,
    door: Agent,
}

impl Team {
    async fn start() -> Self {
        let run = Run::start().await;
        let door = run
            .user
            .request("rail.createWorkstream", json!({"name": "door"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let node = run
            .user
            .request("rail.startDoor", json!({"id": door}))
            .await
            .unwrap();
        let door = ready(&run, node, None).await;
        Self { run, door }
    }

    async fn spawn(&self, name: &str, parent: &Agent) -> Agent {
        let mut params = json!({"name": name, "parent": parent.id, "cwd": self.run.dir.path()});
        let starter = if parent.id == self.door.id {
            &self.run.user
        } else {
            params["role"] = json!("consult");
            params["order"] = json!({"kind": "work", "ask": "Answer questions.", "limits": []});
            &parent.client
        };
        let node = starter.request("agent.spawn", params).await.unwrap();
        ready(&self.run, node, Some(&parent.id)).await
    }

    async fn signal(&self, agent: &Agent, payload: Value) {
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id": agent.id, "attempt": agent.attempt, "payload": payload}),
            )
            .await
            .unwrap();
    }

    async fn turn(&self, agent: &Agent, text: &str) {
        self.signal(
            agent,
            json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}),
        )
        .await;
        self.signal(
            agent,
            json!({"hook_event_name": "Stop", "last_assistant_message": text}),
        )
        .await;
    }

    async fn told(&self, parent: &Agent, children: &[&Agent]) {
        let mut nudged = None;
        let taken = self
            .until("the parent told of each child", async || {
                self.drain().await;
                let lines: Vec<String> = children
                    .iter()
                    .map(|child| format!("{} is ", child.name))
                    .collect();
                let list = self
                    .run
                    .user
                    .request("message.list", json!({}))
                    .await
                    .unwrap();
                let to: Vec<&Value> = list
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|message| message["to"] == parent.id)
                    .collect();
                let sent: Vec<&&Value> = to
                    .iter()
                    .filter(|message| message["status"] == "delivered")
                    .collect();
                let told = lines.iter().all(|line| {
                    sent.iter()
                        .any(|message| message["body"].as_str().unwrap().contains(line))
                });
                if !told && nudged.is_none_or(|at: std::time::Instant| at.elapsed().as_secs() >= 1)
                {
                    nudged = Some(std::time::Instant::now());
                    self.turn(parent, "Noted.").await;
                }
                told.then_some(sent.len() as u64)
            })
            .await;
        drained(&self.run, &parent.id, START_HOOKS + TURN_HOOKS * taken).await;
    }

    async fn dialog(&self, agent: &Agent) {
        self.signal(
            agent,
            json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
                "tool_input": {"command": "ls"}}),
        )
        .await;
    }

    async fn send(&self, from: &Agent, to: &Agent, kind: &str) {
        let hooks = spooled(&self.run, &to.id);
        let sent = from
            .client
            .request(
                "message.send",
                json!({"to": to.id, "kind": kind, "body": ASKS}),
            )
            .await
            .unwrap()["id"]
            .clone();
        drained(&self.run, &to.id, hooks + TURN_HOOKS).await;
        self.until("the Message delivered", async || {
            let message = self
                .run
                .user
                .request("message.get", json!({"id": sent}))
                .await
                .unwrap();
            (message["status"] == "delivered").then_some(())
        })
        .await;
    }

    async fn status(&self, agent: &Agent) -> (String, String) {
        let tree = self.run.user.request("rail.tree", ()).await.unwrap();
        let node = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == agent.id)
            .unwrap()
            .clone();
        (
            node["status"]["kind"].as_str().unwrap().to_owned(),
            node["status"]["label"].as_str().unwrap().to_owned(),
        )
    }

    async fn drain(&self) {
        let root = self.run.dir.path().join("rupq");
        rupd::drain::drain_once(&root, &self.run.daemon.socket).await;
    }

    async fn arrived(&self) -> usize {
        let list = self
            .run
            .user
            .request("message.list", json!({}))
            .await
            .unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .filter(|message| message["to"] == self.door.id)
            .count()
    }

    async fn door_asks(&self, text: &str) {
        self.until(
            "the Door shows needs-you and no Message arrives",
            async || {
                self.drain().await;
                let before = self.arrived().await;
                self.turn(&self.door, text).await;
                let quiet = std::time::Instant::now();
                while quiet.elapsed().as_millis() < 700 {
                    self.drain().await;
                    tokio::task::yield_now().await;
                }
                let after = self.arrived().await;
                (self.status(&self.door).await.0 == "needs-you" && after == before).then_some(())
            },
        )
        .await;
    }

    async fn shows(&self, agent: &Agent, kind: &str, label: Option<&str>) {
        let what = format!("{} shows {kind} {label:?}", agent.id);
        let mut seen = (String::new(), String::new());
        let reached = tokio::time::timeout(BOUND, async {
            loop {
                seen = self.status(agent).await;
                if seen.0 == kind && label.is_none_or(|label| seen.1 == label) {
                    return;
                }
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert!(
            reached.is_ok(),
            "{what}; last seen {seen:?}; Messages {}",
            self.messages().await
        );
    }

    async fn waiting(&self) -> Vec<String> {
        let tree = self.run.user.request("rail.tree", ()).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .filter(|node| node["status"]["kind"] == "needs-you")
            .map(|node| node["id"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn messages(&self) -> String {
        let list = self
            .run
            .user
            .request("message.list", json!({}))
            .await
            .unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .map(|m| {
                format!(
                    "#{} {}>{} {} {} {:?}",
                    m["id"],
                    m["from"]["id"],
                    m["to"],
                    m["kind"],
                    m["status"],
                    m["body"].as_str().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    async fn until<T>(&self, what: &str, mut ready: impl AsyncFnMut() -> Option<T>) -> T {
        let reached = tokio::time::timeout(BOUND, async {
            loop {
                if let Some(value) = ready().await {
                    return value;
                }
                tokio::task::yield_now().await;
            }
        })
        .await;
        match reached {
            Ok(value) => value,
            Err(_) => panic!("{what}; Messages {}", self.messages().await),
        }
    }
}

fn spooled(run: &Run, agent: &str) -> u64 {
    std::fs::read_to_string(run.dir.path().join("rupq/seq").join(agent))
        .ok()
        .and_then(|seq| seq.trim().parse().ok())
        .unwrap_or(0)
}

async fn drained(run: &Run, agent: &str, hooks: u64) {
    let (root, socket) = (run.dir.path().join("rupq"), run.daemon.socket.clone());
    let queue = rpc::spool::queue(&root, &socket);
    tokio::time::timeout(BOUND, async {
        while spooled(run, agent) < hooks
            || rpc::spool::pending(&queue)
                .unwrap()
                .iter()
                .any(|entry| entry.agent() == agent)
        {
            rupd::drain::drain_once(&root, &socket).await;
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the hooks of the fake claude applied");
}

async fn ready(run: &Run, node: Value, parent: Option<&str>) -> Agent {
    let id = node["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(BOUND, async {
        loop {
            let screen = run
                .user
                .request(
                    "terminal.read",
                    json!({"id": node["terminal_id"], "after": 0}),
                )
                .await
                .unwrap();
            if screen["text"].as_str().unwrap().contains("READY") {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the fake claude is ready");
    drained(run, &id, START_HOOKS).await;
    for event in ["UserPromptSubmit", "Stop"] {
        run.user
            .request(
                "agent.signal",
                json!({"id": id, "attempt": node["attempt"],
                    "payload": {"hook_event_name": event, "prompt": "Wait for questions"}}),
            )
            .await
            .unwrap();
    }
    let client = Client::connect(&run.daemon.socket).await.unwrap();
    client
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": id, "parent": parent}}),
        )
        .await
        .unwrap();
    client
        .request("agent.channelUp", json!({"id": id}))
        .await
        .unwrap();
    Agent {
        id,
        name: node["name"].as_str().unwrap().to_owned(),
        attempt: node["attempt"].clone(),
        client,
    }
}

async fn kinds(events: &mut Client, ids: &[&str]) -> Vec<(String, Kind)> {
    let mut seen = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(std::time::Duration::from_millis(300), events.next_event()).await
    {
        if let EventData::AgentStatus(status) = event.data
            && ids.contains(&status.id.as_str())
        {
            seen.push((status.id.clone(), status.status.kind));
        }
    }
    seen
}

async fn subscribe(team: &Team) -> Client {
    let events = Client::connect(&team.run.daemon.socket).await.unwrap();
    events.request("events.subscribe", json!({})).await.unwrap();
    events
}

#[tokio::test]
async fn oap1_a_child_that_messages_its_door_waits_on_it() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.send(&child, &team.door, "question").await;
    team.shows(&child, "blocked", Some("waits on door")).await;
    team.turn(&child, ASKS).await;
    team.told(&team.door, &[&child]).await;
    team.door_asks(ASKS).await;
    team.shows(&child, "blocked", Some("waits on door")).await;
    team.shows(&team.door, "needs-you", None).await;
}

#[tokio::test]
async fn oap1_a_terminal_only_ask_is_the_child_and_the_door_holds_nothing() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.turn(&child, ASKS).await;
    team.told(&team.door, &[&child]).await;
    team.turn(&team.door, "The child asks: which branch should it use?")
        .await;
    team.shows(&team.door, "idle", None).await;
    team.shows(&child, "needs-you", None).await;
}

#[tokio::test]
async fn oap1_a_native_dialog_echoed_by_the_door_is_the_child_ask() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.dialog(&child).await;
    team.told(&team.door, &[&child]).await;
    team.turn(&team.door, "The child asks: may it run ls?")
        .await;
    team.shows(&team.door, "idle", None).await;
    team.shows(&child, "needs-you", None).await;
}

#[tokio::test]
async fn u10290a_a_door_that_relays_the_child_prompt_leaves_the_child_alone_waiting() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.dialog(&child).await;
    team.told(&team.door, &[&child]).await;
    team.turn(
        &team.door,
        "Approve the Python script that lists git worktrees and branches in that Terminal?",
    )
    .await;
    team.shows(&team.door, "idle", None).await;
    team.shows(&child, "needs-you", None).await;
    assert_eq!(team.waiting().await, std::slice::from_ref(&child.id));
}

#[tokio::test]
async fn oap1_two_children_and_one_merged_question_give_the_door_one_entry() {
    let team = Team::start().await;
    let a = team.spawn("a", &team.door).await;
    let b = team.spawn("b", &team.door).await;
    team.send(&a, &team.door, "question").await;
    team.send(&b, &team.door, "question").await;
    team.shows(&a, "blocked", Some("waits on door")).await;
    team.shows(&b, "blocked", Some("waits on door")).await;
    team.told(&team.door, &[&a, &b]).await;
    team.door_asks("Both children ask: which branch should they use?")
        .await;
    team.shows(&a, "blocked", Some("waits on door")).await;
    team.shows(&b, "blocked", Some("waits on door")).await;
    team.shows(&team.door, "needs-you", None).await;
}

#[tokio::test]
async fn oap1_a_chain_gives_the_door_the_one_entry() {
    let team = Team::start().await;
    let sub = team.spawn("sub", &team.door).await;
    let grandchild = team.spawn("g", &sub).await;
    team.send(&grandchild, &sub, "question").await;
    team.send(&sub, &team.door, "question").await;
    team.shows(&grandchild, "blocked", Some("waits on sub"))
        .await;
    team.shows(&sub, "blocked", Some("waits on door")).await;
    team.told(&team.door, &[&sub]).await;
    team.door_asks(ASKS).await;
    team.shows(&grandchild, "blocked", Some("waits on sub"))
        .await;
    team.shows(&sub, "blocked", Some("waits on door")).await;
    team.shows(&team.door, "needs-you", None).await;
}

#[tokio::test]
async fn oap2_a_stopped_door_leaves_the_ask_with_the_child() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.send(&child, &team.door, "question").await;
    team.shows(&child, "blocked", Some("waits on door")).await;
    team.run
        .user
        .request("agent.stop", json!({"id": team.door.id}))
        .await
        .unwrap();
    team.shows(&child, "needs-you", Some("Door stopped · 1 waiting"))
        .await;
    assert_ne!(team.status(&team.door).await.0, "needs-you");
}

#[tokio::test]
async fn oap2_a_restarted_door_takes_the_ask_back() {
    let mut team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.send(&child, &team.door, "question").await;
    team.run
        .user
        .request("agent.stop", json!({"id": team.door.id}))
        .await
        .unwrap();
    team.shows(&child, "needs-you", Some("Door stopped · 1 waiting"))
        .await;
    let node = team
        .run
        .user
        .request("rail.startDoor", json!({"id": team.door.id}))
        .await
        .unwrap();
    team.door = ready(&team.run, node, None).await;
    team.shows(&child, "blocked", Some("waits on door")).await;
}

#[tokio::test]
async fn oap3_the_forwarded_answer_clears_the_door_and_starts_the_child() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    team.send(&child, &team.door, "question").await;
    team.shows(&child, "blocked", Some("waits on door")).await;
    team.turn(&child, ASKS).await;
    team.told(&team.door, &[&child]).await;
    team.turn(&team.door, ASKS).await;
    team.shows(&team.door, "needs-you", None).await;
    let mut events = subscribe(&team).await;
    team.signal(
        &team.door,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "Use main."}),
    )
    .await;
    team.send(&team.door, &child, "note").await;
    team.signal(
        &team.door,
        json!({"hook_event_name": "Stop", "last_assistant_message": "Forwarded."}),
    )
    .await;
    team.shows(&team.door, "idle", None).await;
    let seen = kinds(&mut events, &[&child.id]).await;
    assert!(
        seen.iter().any(|(_, kind)| *kind == Kind::Working),
        "the child started on the answer: {seen:?}"
    );
    assert!(
        !seen.iter().any(|(_, kind)| *kind == Kind::Blocked),
        "the child waits on nothing once answered: {seen:?}"
    );
}

#[tokio::test]
async fn oap3_a_door_that_answers_the_child_itself_holds_nothing() {
    let team = Team::start().await;
    let child = team.spawn("c", &team.door).await;
    let mut events = subscribe(&team).await;
    team.send(&child, &team.door, "question").await;
    team.send(&team.door, &child, "note").await;
    team.shows(&child, "idle", None).await;
    team.shows(&team.door, "idle", None).await;
    let seen = kinds(&mut events, &[&child.id, &team.door.id]).await;
    assert!(
        !seen.iter().any(|(_, kind)| *kind == Kind::NeedsYou),
        "no holder at any moment: {seen:?}"
    );
}
