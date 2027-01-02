use super::*;
use crate::inbox::tests::{BatchRail, live};
use contracts::agent::Channel;
use contracts::message::SendParams;

pub(super) struct Typist {
    reads: std::sync::atomic::AtomicBool,
    pub(super) typed: Mutex<Vec<String>>,
    pub(super) fail: std::sync::atomic::AtomicBool,
    pub(super) late: std::sync::atomic::AtomicBool,
    pub(super) busy: std::sync::atomic::AtomicBool,
    pub(super) now: std::sync::atomic::AtomicI64,
    pub(super) plugin: Mutex<std::collections::VecDeque<Handover>>,
    pub(super) handed: Mutex<Vec<(u32, String)>>,
    pub(super) stored: Mutex<Option<Stored>>,
    pub(super) queue_waits: std::sync::atomic::AtomicBool,
    pub(super) wait: Mutex<Option<agents::Wait>>,
    pub(super) enters: std::sync::atomic::AtomicUsize,
    pub(super) dir: std::path::PathBuf,
    pub(super) clears: std::sync::atomic::AtomicUsize,
    pub(super) idle: Mutex<Option<i64>>,
    pub(super) keys: tokio::sync::Notify,
    pub(super) inbox: std::sync::atomic::AtomicBool,
}

#[async_trait]
impl NoteInbox for Typist {
    async fn has_inbox(&self, _: &str) -> bool {
        self.inbox.load(std::sync::atomic::Ordering::SeqCst)
    }
    async fn check(&self, agent: &str) -> Inbox {
        if self.has_inbox(agent).await {
            Inbox::Ok
        } else {
            Inbox::Missing
        }
    }
    async fn write(&self, agent: &str, entries: &[Entry]) -> Result<(), Inbox> {
        if !self.has_inbox(agent).await {
            return Err(Inbox::Missing);
        }
        lock(&self.typed).extend(entries.iter().map(|entry| entry.text.clone()));
        Ok(())
    }
    async fn reads_input(&self, _: &str) -> bool {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }
    async fn clear_draft(&self, _: &str) {
        self.clears
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        lock(&self.wait).take_if(|wait| *wait == agents::Wait::Draft);
    }
    async fn typed(&self) {
        self.keys.notified().await;
    }
    fn draft_idle_ms(&self, _: &str) -> Option<i64> {
        *lock(&self.idle)
    }
    async fn prompt(&self, _: &str, text: &str) -> Result<(), PromptError> {
        if let Some(wait) = *lock(&self.wait) {
            return Err(PromptError::Wait {
                id: "agy-1".into(),
                name: "agy-1".into(),
                wait,
            });
        }
        if self.busy.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PromptError::Busy {
                id: "agy-1".into(),
                name: "agy-1".into(),
                kind: Kind::Working,
            });
        }
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PromptError::Rail(RpcError::internal(
                "the Terminal refused the write",
            )));
        }
        lock(&self.typed).push(text.to_owned());
        if self.late.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PromptError::NotAccepted {
                id: "agy-1".into(),
                name: "agy-1".into(),
                typed: true,
                screen: Vec::new(),
            });
        }
        Ok(())
    }
    async fn enter(&self, _: &str) -> Result<(), PromptError> {
        if let Some(wait) = *lock(&self.wait) {
            return Err(PromptError::Wait {
                id: "agy-1".into(),
                name: "agy-1".into(),
                wait,
            });
        }
        self.enters
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    async fn transcript_end(&self, _: &str) -> Option<contracts::message::TranscriptEnd> {
        let path = self.dir.join("rollout.jsonl");
        let bytes = std::fs::metadata(&path).ok()?.len();
        Some(contracts::message::TranscriptEnd {
            path: path.to_str()?.to_owned(),
            bytes: i64::try_from(bytes).ok()?,
        })
    }
    async fn hand_over(&self, _: &str, message: u32, text: &str) -> Handover {
        let Some(reply) = lock(&self.plugin).pop_front() else {
            return Handover::Typed;
        };
        if reply != Handover::Typed {
            lock(&self.handed).push((message, text.to_owned()));
        }
        reply
    }
    async fn stored(&self, _: &str, _: u32) -> Option<Stored> {
        *lock(&self.stored)
    }
    async fn queue_waits(&self, _: &str) -> bool {
        self.queue_waits.load(std::sync::atomic::Ordering::SeqCst)
    }
    async fn read_stop(&self, _: &str, _: &str, payload: &Value) -> agents::StopRead {
        let continued = payload.get("stop_hook_active").and_then(Value::as_bool);
        match (payload.get("turn_id").and_then(Value::as_str), continued) {
            (Some(turn), Some(continued)) => agents::StopRead::Turn(agents::StopTurn {
                turn: turn.to_owned(),
                continued,
                block: |reason| serde_json::json!({"decision": "block", "reason": reason}),
            }),
            _ => agents::StopRead::Malformed,
        }
    }
}

pub(super) async fn idle_agy(channel: Channel) -> (Messages, Arc<BatchRail>, Arc<Typist>, Ctx) {
    let rail = Arc::new(BatchRail::default());
    let mut child = live("agy-1");
    let door = child.door_mut().unwrap();
    door.status_revision = Some(contracts::agent::Ordinal::first());
    door.attempt = Some(contracts::agent::Ordinal::first());
    door.channel = Some(channel);
    door.status = Some(contracts::Status {
        kind: Kind::Idle,
        label: "idle".into(),
        since: 100_000,
        finished: "1".into(),
        waiting: None,
    });
    lock(&rail.nodes).push(child);
    let typist = Arc::new(Typist {
        typed: Mutex::default(),
        fail: false.into(),
        late: false.into(),
        busy: false.into(),
        now: 100_000.into(),
        plugin: Mutex::default(),
        handed: Mutex::default(),
        reads: false.into(),
        stored: Mutex::default(),
        queue_waits: false.into(),
        wait: Mutex::default(),
        enters: 0.into(),
        dir: tempfile::tempdir().unwrap().keep(),
        clears: 0.into(),
        idle: Mutex::new(Some(i64::MAX)),
        keys: tokio::sync::Notify::new(),
        inbox: std::sync::atomic::AtomicBool::new(false),
    });
    let (messages, ctx) = open(&rail, &typist);
    (messages, rail, typist, ctx)
}

pub(super) fn open(rail: &Arc<BatchRail>, typist: &Arc<Typist>) -> (Messages, Ctx) {
    let touches = Arc::new(provenance::Touches::in_memory().unwrap());
    let clock = Arc::clone(typist);
    let env = Env {
        touches: Arc::clone(&touches),
        clock: Arc::new(move || clock.now.load(std::sync::atomic::Ordering::SeqCst)),
        fault: Arc::new(|_| Ok(())),
    };
    let bus = Bus::new();
    let messages = Messages::open_with(&typist.dir, bus.clone(), rail.clone(), env).unwrap();
    messages.listen();
    messages.set_inbox(typist.clone());
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches,
    };
    (messages, ctx)
}

pub(super) fn note(body: &str) -> SendParams {
    SendParams {
        to: "agy-1".into(),
        kind: MessageKind::Note,
        body: body.into(),
        reply_to: None,
        urgent: None,
    }
}

#[tokio::test(start_paused = true)]
async fn ay19_a_message_to_an_agy_agent_with_a_missing_channel_stays_pending() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let ctx = Ctx {
        actor: Actor {
            kind: contracts::ActorKind::Agent,
            id: "door".into(),
            ..ctx.actor.clone()
        },
        ..ctx
    };
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    assert_eq!(sent.status, MessageStatus::Pending);
    assert_eq!(sent.waiting.as_deref(), Some(failure::NO_CHANNEL));
    assert!(lock(&typist.typed).is_empty());

    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(lock(&typist.typed).len(), 1);
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ay19_a_failed_terminal_write_leaves_the_message_pending() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    typist.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Pending);
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    assert!(
        shown
            .waiting
            .as_deref()
            .is_some_and(|cause| cause.contains("the Terminal refused the write")),
        "{:?}",
        shown.waiting
    );

    typist
        .fail
        .store(false, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(lock(&typist.typed).len(), 1);
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn hm1_a_waiting_message_keeps_one_delivery_row_however_often_it_is_retried() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    lock(&messages.inner.store)
        .db
        .execute(
            "INSERT OR REPLACE INTO instruction_homes(agent,home) VALUES('agy-1',NULL)",
            [],
        )
        .unwrap();
    *lock(&typist.wait) = Some(agents::Wait::Draft);
    let sent = messages.send(&ctx, note("hello")).await.unwrap();

    for _ in 0..5 {
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    }

    let rows: u32 = lock(&messages.inner.store)
        .db
        .query_row(
            "SELECT count(*) FROM instruction_deliveries WHERE message=?1",
            [sent.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test(start_paused = true)]
async fn ay37_the_users_text_to_a_missing_channel_is_typed() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Missing).await;
    typist
        .reads
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    assert_eq!(sent.status, MessageStatus::Delivered, "{:?}", sent.waiting);
    assert_eq!(lock(&typist.typed).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn ay38_a_retry_that_writes_nothing_says_why() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    typist.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    messages.send(&ctx, note("hello")).await.unwrap();

    let why = messages.retry_delivery("agy-1").await;
    assert!(
        why.as_deref()
            .is_some_and(|why| why.contains("the Terminal refused the write")),
        "{why:?}"
    );

    typist
        .fail
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(messages.retry_delivery("agy-1").await, None);
}

#[tokio::test(start_paused = true)]
async fn ap2b_a_receiver_at_done_with_its_program_running_takes_its_messages() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
    let status = |kind: Kind, revision: &str| {
        let mut nodes = lock(&rail.nodes);
        let door = nodes[0].door_mut().unwrap();
        door.status.as_mut().unwrap().kind = kind;
        door.status_revision = contracts::agent::Ordinal::parse(revision);
    };
    status(Kind::Working, "2");
    messages.send(&ctx, note("mid-turn")).await.unwrap();
    assert!(lock(&typist.typed).is_empty());
    status(Kind::Done, "3");
    crate::delivery::on_status(&messages.inner, "agy-1", "1", "3", Kind::Done).await;
    assert_eq!(lock(&typist.typed).len(), 1, "not typed while it worked");
    messages.send(&ctx, note("at rest")).await.unwrap();
    assert_eq!(lock(&typist.typed).len(), 2, "sent while it rests");

    lock(&rail.nodes)[0].door_mut().unwrap().terminal_id = None;
    crate::delivery::on_status(&messages.inner, "agy-1", "1", "3", Kind::Done).await;
    let sent = messages.send(&ctx, note("gone")).await;
    assert_eq!(lock(&typist.typed).len(), 2, "its program is gone");
    assert!(sent.is_err_and(|err| err.to_string().contains("no Terminal is attached")));
}

#[tokio::test(start_paused = true)]
async fn u6296b_a_stopped_agent_whose_program_still_runs_is_not_typed_to() {
    for channel in [Channel::Up, Channel::Missing] {
        let (messages, rail, typist, ctx) = idle_agy(channel).await;
        {
            let mut nodes = lock(&rail.nodes);
            let status = nodes[0].door_mut().unwrap().status.as_mut().unwrap();
            (status.kind, status.label) = (Kind::Done, contracts::agent::STOPPED_LABEL.into());
        }
        let sent = messages.send(&ctx, note("hello")).await.unwrap();
        assert!(lock(&typist.typed).is_empty());
        assert_eq!(sent.status, MessageStatus::Pending);
        assert_eq!(sent.waiting.as_deref(), Some(failure::RECEIVER_STOPPED));
    }
}
