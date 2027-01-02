use contracts::agent::{EndedBy, NodeKind, Ordinal};

use super::*;
use crate::digest::{Seen, Sources};

#[test]
fn asl5_a_sleep_tells_the_parent_nothing() {
    for kind in [Kind::Idle, Kind::Blocked] {
        let door = node("m", NodeKind::Workstream, false, None);
        let mut child = agent_node("a", kind);
        child.base.parent = Some("m".into());
        let live = child.door_mut().unwrap();
        live.attempt = Ordinal::parse("1");
        live.status_revision = Ordinal::parse("1");
        assert!(delivery::takes_now(&child, false));
        let sources = |nodes| Sources {
            nodes,
            ..Default::default()
        };
        let seen = Seen::default();
        let awake = [door.clone(), child.clone()];
        seen.baseline(&sources(&awake));

        let asleep = child.door_mut().unwrap();
        asleep.can_resume = true;
        asleep.terminal_id = None;
        asleep.ended_by = Some(EndedBy::Asleep);
        asleep.status.as_mut().unwrap().label = agents::ASLEEP.into();
        assert!(!delivery::ended(&child));
        assert!(!delivery::takes_now(&child, false));
        assert!(seen.changed(&sources(&[door, child])).is_empty());
    }
}

const CONVERSATION: &str = "00000000-0000-4000-8000-00000000a512";
const SLEPT: &str =
    "roundup slept your idle program; the user did not interrupt you. Go on with your order.";

struct World {
    dir: tempfile::TempDir,
    bus: Bus,
    agents: Arc<agents::Agents>,
    messages: Messages,
    read: Arc<StdMutex<Vec<String>>>,
}

impl World {
    fn open() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake-claude");
        std::fs::write(
            &fake,
            "#!/bin/sh\ncase \"$1\" in\n--version) echo '2.1.300 (Claude Code)'; exit 0;;\n\
             plugin) echo 'Q11 runtime hook closure: 1 pass'; exit 0;;\nesac\n\
             stty raw isig -echo; printf '❯ \\033]0;\\342\\234\\263 Claude Code\\007'\n\
             printf '%s' \"$PWD $*\" | tr '\\n' ' ' >> argv; echo >> argv; exec cat >> typed\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rup = dir.path().join("rup");
        std::fs::write(&rup, "").unwrap();
        let transcripts = dir.path().join("projects/-fixture");
        std::fs::create_dir_all(&transcripts).unwrap();
        std::fs::write(transcripts.join(format!("{CONVERSATION}.jsonl")), "{}\n").unwrap();
        let bus = Bus::new();
        let launcher = agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            dir.path().join("claude.json"),
            rup,
            None,
        );
        let terminals = Arc::new(terminal::Terminals::open(dir.path(), bus.clone()).unwrap());
        let agents = Arc::new(
            agents::Agents::open_with(
                dir.path(),
                bus.clone(),
                terminals,
                launcher,
                agents::worktree::Git::from_env(),
                agents::Quiet::default().shared(),
            )
            .unwrap()
            .with_channel_wait(false),
        );
        let messages = Messages::open(dir.path(), bus.clone(), agents.clone()).unwrap();
        messages.set_inbox(agents.clone());
        Self {
            dir,
            bus,
            agents,
            messages,
            read: Arc::default(),
        }
    }

    fn ctx(&self, actor: Actor) -> Ctx {
        Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::new(Touches::in_memory().unwrap()),
        }
    }

    async fn agents(&self, actor: Actor, method: &str, params: Value) -> Value {
        self.agents
            .call(&self.ctx(actor), method, params)
            .await
            .unwrap()
    }

    async fn send(&self, from: Actor, to: &str, body: &str) -> Value {
        let params = json!({"to": to, "kind": "note", "body": body});
        self.messages
            .call(&self.ctx(from), "message.send", params)
            .await
            .unwrap()
    }

    async fn attempt(&self, id: &str) -> Value {
        let tree = self.agents(Actor::user(), "rail.tree", Value::Null).await;
        let nodes = tree.as_array().unwrap();
        nodes.iter().find(|n| n["id"] == id).unwrap()["attempt"].clone()
    }

    async fn signal(&self, id: &str, payload: Value) {
        let params = json!({"id": id, "attempt": self.attempt(id).await, "payload": payload});
        self.agents(Actor::user(), "agent.signal", params).await;
    }

    async fn started(&self, id: &str, source: &str) {
        self.agents
            .listen_for_test(id, Arc::clone(&self.read))
            .await
            .unwrap();
        self.signal(
            id,
            json!({"hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": source}),
        )
        .await;
    }

    async fn turn(&self, id: &str, prompt: &str) {
        self.signal(
            id,
            json!({"hook_event_name": "UserPromptSubmit", "prompt": prompt}),
        )
        .await;
        self.signal(id, json!({"hook_event_name": "Stop"})).await;
    }

    async fn asleep(&self) -> String {
        let params = json!({"cwd": self.dir.path()});
        let node = self.agents(Actor::user(), "agent.spawn", params).await;
        let id = node["id"].as_str().unwrap().to_owned();
        until("the first launch", async || self.launches().len() == 1).await;
        self.started(&id, "startup").await;
        self.turn(&id, "order").await;
        until("the Agent's rest", async || {
            self.agents.rest_for_test(&id).await.is_some()
        })
        .await;
        let rest = self.agents.rest_for_test(&id).await.unwrap();
        self.agents.sleep_from_for_test(&id, rest).await.unwrap();
        id
    }

    async fn woken(&self, id: &str) {
        until("the wake's launch", async || self.launches().len() == 2).await;
        until("the wake's Attempt", async || self.attempt(id).await != "1").await;
        self.started(id, "resume").await;
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }

    fn launches(&self) -> Vec<String> {
        self.file("argv").lines().map(str::to_owned).collect()
    }

    fn read(&self) -> Vec<String> {
        self.read.lock().unwrap().clone()
    }
}

async fn until(what: &str, holds: impl AsyncFn() -> bool) {
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(20));
    for _ in 0..500 {
        if holds().await {
            return;
        }
        tick.tick().await;
    }
    panic!("{what} never came");
}

#[tokio::test]
async fn asl7_a_message_wakes_then_arrives_once() {
    let w = World::open();
    let id = w.asleep().await;
    let senders = [Actor::daemon(), agent("a"), Actor::user()];
    let sends = async {
        let mut sent = Vec::new();
        for (at, from) in senders.into_iter().enumerate() {
            sent.push(w.send(from, &id, &format!("body {at}")).await);
        }
        sent
    };
    let wake = async {
        until("the wake's launch", async || w.launches().len() == 2).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(w.read().is_empty(), "nothing arrives before SessionStart");
        w.woken(&id).await;
    };

    let (sent, ()) = tokio::join!(sends, wake);
    assert_eq!(sent[0]["status"], "pending");
    for at in 0..3 {
        until("each Message", async || w.read().len() > at).await;
        w.turn(&id, &w.read()[at]).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let read = w.read();
    assert_eq!(read.len(), 3, "{read:?}");
    for (at, text) in read.iter().enumerate() {
        assert!(text.contains(&format!("body {at}")), "{read:?}");
    }
    let launches = w.launches();
    assert_eq!(launches.len(), 2, "{launches:?}");
    assert!(launches[1].contains(&format!("--resume {CONVERSATION}")));
    let folder = |line: &str| line.split(' ').next().unwrap().to_owned();
    assert_eq!(folder(&launches[0]), folder(&launches[1]));
}

#[tokio::test]
async fn asl12_the_slept_line_rides_with_the_text() {
    #[derive(Debug, Clone, Copy)]
    enum Text {
        Message,
        Wake,
        Prompt,
    }
    for (by, text, told) in [
        (agent("a"), Text::Message, true),
        (Actor::daemon(), Text::Wake, true),
        (agent("a"), Text::Prompt, true),
        (Actor::user(), Text::Prompt, false),
        (Actor::user(), Text::Message, false),
    ] {
        let w = World::open();
        let id = w.asleep().await;
        let send = async {
            match text {
                Text::Message => drop(w.send(by.clone(), &id, "carry on").await),
                Text::Wake => {
                    let ids = ["a".to_owned()];
                    let wake = w
                        .messages
                        .save_wake(&id, &ids, false, &[], 0, None)
                        .unwrap();
                    w.messages
                        .fire_wake(wake.id, &id, ids.to_vec(), "carry on".into())
                        .await
                        .unwrap();
                }
                Text::Prompt => {
                    let params = json!({"id": id, "text": "carry on"});
                    w.agents(by.clone(), "agent.prompt", params).await;
                }
            }
        };
        let wake = async {
            w.woken(&id).await;
            until("the text", async || {
                w.read().concat().contains("carry on") || w.file("typed").contains("carry on")
            })
            .await;
            w.turn(&id, "carry on").await;
        };
        tokio::join!(send, wake);
        let first = [w.read().concat(), w.file("typed")].concat();
        w.send(agent("a"), &id, "and again").await;
        until("the next text", async || {
            w.read().concat().contains("and again")
        })
        .await;

        let all = [w.read().concat(), w.file("typed")].concat();
        assert_eq!(
            first.contains(&format!("{SLEPT}\ncarry on")),
            told,
            "{by:?} {text:?}: {first}"
        );
        assert_eq!(
            all.matches("roundup slept").count(),
            usize::from(told),
            "{all}"
        );
        assert!(!all.contains("roundup quit"), "{all}");
    }
}
