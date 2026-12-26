use crate::fake_github;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use contracts::ci::CiReport;
use contracts::{Actor, ActorKind};
use fake_github::{FakeGithub, report};
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use rupd::github_channel::{Channel, CiRail, Shown, apply, read_before_lapse};
use serde_json::{Value, json};
use todos::{Judge, LEASE_MS, Lease, Reports, Todos};

const TICK: Duration = Duration::from_millis(40);
const MIN: u64 = 60_000;

fn hum() -> Actor {
    Actor {
        kind: ActorKind::Ext,
        id: "ext:hum".into(),
        parent: None,
    }
}

struct World {
    data: tempfile::TempDir,
    bus: Bus,
    touches: Arc<Touches>,
    todos: Todos,
    pads: pads::Pads,
    reports: Reports,
}

struct NoRail;

#[async_trait::async_trait]
impl CiRail for NoRail {
    async fn show(&self, _ctx: &Ctx, _shown: &Shown) -> Result<(), rpc::RpcError> {
        Ok(())
    }
}

struct Away;

impl Judge for Away {
    fn connected(&self, _holder: &Actor) -> bool {
        false
    }

    fn report_waits(&self, _lease: &Lease) -> bool {
        false
    }
}

impl World {
    fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let touches = Arc::new(Touches::in_memory().unwrap());
        let (todos, pads, reports) = Self::stores(data.path(), &bus);
        Self {
            data,
            bus,
            touches,
            todos,
            pads,
            reports,
        }
    }

    fn stores(dir: &Path, bus: &Bus) -> (Todos, pads::Pads, Reports) {
        (
            Todos::open(dir, bus.clone()).unwrap(),
            pads::Pads::open(dir, bus.clone()).unwrap(),
            Reports::open(dir).unwrap(),
        )
    }

    fn reopen(&mut self) {
        (self.todos, self.pads, self.reports) = Self::stores(self.data.path(), &self.bus);
    }

    fn ctx(&self, actor: Actor) -> Ctx {
        Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        }
    }

    async fn todo_call(&self, actor: Actor, method: &str, params: Value) -> Value {
        self.todos
            .call(&self.ctx(actor), method, params)
            .await
            .unwrap()
    }

    async fn held(&self) -> (u32, String) {
        let made = self
            .todo_call(
                Actor::user(),
                "todo.create",
                json!({"title": "t", "body": "b"}),
            )
            .await;
        let id = u32::try_from(made["id"].as_u64().unwrap()).unwrap();
        let owner = serde_json::to_value(hum()).unwrap();
        self.todo_call(
            Actor::user(),
            "todo.assign",
            json!({"id": id, "owner": owner}),
        )
        .await;
        (id, self.todos.lease(id).unwrap().unwrap().hold.to_string())
    }

    async fn todo(&self, id: u32) -> Value {
        self.todo_call(Actor::user(), "todo.get", json!({"id": id}))
            .await
    }

    async fn thread(&self, id: u32) -> Vec<Value> {
        self.todo_call(Actor::user(), "todo.comments", json!({"id": id}))
            .await
            .as_array()
            .unwrap()
            .clone()
    }

    async fn pad(&self, name: &str, text: &str) {
        let params = json!({"name": name, "text": text});
        self.pads
            .call(&self.ctx(Actor::user()), "pad.create", params)
            .await
            .unwrap();
    }

    fn pad_now(&self, name: &str) -> (String, u64) {
        let source = pads::source(&storage::connect(self.data.path()).unwrap(), name)
            .unwrap()
            .unwrap();
        (source.pad.text, source.pad.revision)
    }

    async fn apply(&self, todo: u32, report: &str) -> Result<(), rpc::RpcError> {
        let report: CiReport = serde_json::from_str(report).unwrap();
        apply(
            &self.reports,
            &NoRail,
            &self.ctx(Actor::daemon()),
            todo,
            &report,
        )
        .await
    }

    fn change(&self, todo: u32) -> u64 {
        storage::connect(self.data.path())
            .unwrap()
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM changes WHERE todo = ?1",
                [todo],
                |row| row.get::<_, u32>(0),
            )
            .unwrap()
            .into()
    }

    async fn poll(&self, fake: &FakeGithub, todo: u32) {
        let ctx = self.ctx(Actor::daemon());
        let ctx = &ctx;
        Channel::with_gh(fake.project(), fake.gh().into(), TICK)
            .poll(&mut |r: CiReport| async move { apply(&self.reports, &NoRail, ctx, todo, &r).await })
            .await
            .unwrap();
    }

    fn mark(&self, agent: &str) -> i64 {
        storage::connect(self.data.path())
            .unwrap()
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM report_marks WHERE agent = ?1",
                [agent],
                |row| row.get(0),
            )
            .unwrap()
    }
}

fn line(hold: &str, seq: u64, kind: Value) -> String {
    report(hold, "k1", "a", seq, kind)
}

fn status(label: &str) -> Value {
    json!({"type": "status", "status_kind": "working", "label": label})
}

fn todo_write(todo: u32, change: u64, title: &str) -> Value {
    json!({"type": "todo_write", "todo": todo, "change": change, "title": title, "body": "new", "done": false})
}

#[tokio::test]
async fn hu12b_a_report_and_its_mark_commit_together() {
    let w = World::new();
    let (id, hold) = w.held().await;
    let write = line(&hold, 1, todo_write(id, w.change(id), "from ci"));
    let db = storage::connect(w.data.path()).unwrap();
    db.execute_batch("CREATE TRIGGER full BEFORE INSERT ON report_marks BEGIN SELECT RAISE(ABORT, 'disk full'); END")
        .unwrap();
    assert!(w.apply(id, &write).await.is_err());
    assert_eq!(w.todo(id).await["title"], "t", "no effect without its Mark");
    let marked = |db: &rusqlite::Connection| {
        db.query_row("SELECT COUNT(*) FROM report_marks", [], |row| {
            row.get::<_, u32>(0)
        })
        .unwrap()
    };
    assert_eq!(marked(&db), 0);

    db.execute_batch("DROP TRIGGER full").unwrap();
    w.apply(id, &write).await.unwrap();
    assert_eq!(w.todo(id).await["title"], "from ci");
    assert_eq!(marked(&db), 1);
}

#[tokio::test]
async fn hu12b_a_report_is_applied_once_across_a_quit() {
    let mut w = World::new();
    let (id, hold) = w.held().await;
    let fake = FakeGithub::new();
    let at = w.change(id);
    fake.push_reports(
        "k1",
        "a",
        &[
            line(&hold, 1, todo_write(id, at, "from ci")),
            line(&hold, 2, status("two")),
        ],
    );
    w.poll(&fake, id).await;
    assert_eq!(w.todo(id).await["title"], "from ci");
    assert_eq!(w.mark("k1/a"), 2);

    w.reopen();
    w.poll(&fake, id).await;
    assert!(
        w.thread(id).await.is_empty(),
        "the stale repeat posted nothing"
    );
    assert_eq!(w.todo(id).await["title"], "from ci");
}

#[tokio::test]
async fn hu12b_a_report_of_an_ended_hold_posts_on_the_thread() {
    let w = World::new();
    let (id, hold) = w.held().await;
    w.pad("p", "one").await;
    let (_, revision) = w.pad_now("p");
    let owner = serde_json::to_value(Actor::user()).unwrap();
    w.todo_call(
        Actor::user(),
        "todo.assign",
        json!({"id": id, "owner": owner.clone()}),
    )
    .await;
    let before = w.todo(id).await;

    let write = line(&hold, 1, todo_write(id, w.change(id), "late"));
    let pad = line(
        &hold,
        2,
        json!({"type": "pad_write", "name": "p", "revision": revision, "text": "late"}),
    );
    let ask = line(
        &hold,
        3,
        json!({"type": "question", "text": "still there?", "choices": []}),
    );
    let capped = line(&hold, 4, json!({"type": "capped"}));
    for each in [&write, &pad, &ask, &capped] {
        w.apply(id, each).await.unwrap();
    }
    assert_eq!(w.thread(id).await.len(), 3, "the three with text post");
    assert_eq!(w.todo(id).await, before, "no owner or Todo change");
    assert_eq!(w.todo(id).await["owner"], owner);
    assert_eq!(w.pad_now("p"), ("one".into(), revision));
    assert!(w.thread(id).await.iter().all(|c| c["question"].is_null()));
}

#[tokio::test]
async fn hu12b_a_stale_write_goes_on_the_thread() {
    let w = World::new();
    let (id, hold) = w.held().await;
    w.pad("p", "one").await;
    let (_, revision) = w.pad_now("p");
    let seen = w.change(id);
    w.todo_call(
        Actor::user(),
        "todo.update",
        json!({"id": id, "title": "user edit"}),
    )
    .await;
    w.pads
        .call(
            &w.ctx(Actor::user()),
            "pad.write",
            json!({"name": "p", "text": "user edit"}),
        )
        .await
        .unwrap();

    w.apply(id, &line(&hold, 1, todo_write(id, seen, "ci")))
        .await
        .unwrap();
    w.apply(
        id,
        &line(
            &hold,
            2,
            json!({"type": "pad_write", "name": "p", "revision": revision, "text": "ci"}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(w.thread(id).await.len(), 2);
    assert_eq!(w.todo(id).await["title"], "user edit");
    assert_eq!(w.pad_now("p").0, "user edit");

    let fresh = w.change(id);
    let (_, now) = w.pad_now("p");
    w.apply(id, &line(&hold, 3, todo_write(id, fresh, "ci")))
        .await
        .unwrap();
    w.apply(
        id,
        &line(
            &hold,
            4,
            json!({"type": "pad_write", "name": "p", "revision": now, "text": "ci"}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(w.todo(id).await["title"], "ci");
    assert_eq!(w.pad_now("p").0, "ci");
    assert_eq!(w.thread(id).await.len(), 2, "a current write posts nothing");
}

#[tokio::test]
async fn hu12b_a_report_renews_the_lease() {
    let w = World::new();
    let (id, hold) = w.held().await;
    let ctx = w.ctx(Actor::daemon());
    w.todos.advance(&ctx, 9 * MIN, &Away).unwrap();
    assert_eq!(w.todos.lease(id).unwrap().unwrap().idle_ms, 9 * MIN);
    w.apply(id, &line(&hold, 1, status("working")))
        .await
        .unwrap();
    assert_eq!(w.todos.lease(id).unwrap().unwrap().idle_ms, 0);
}

#[tokio::test]
async fn hu12b_a_due_lease_reads_github_before_it_lapses() {
    let w = World::new();
    let (id, hold) = w.held().await;
    let ctx = w.ctx(Actor::daemon());
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[line(&hold, 1, status("alive"))]);
    w.todos.advance(&ctx, LEASE_MS - MIN, &Away).unwrap();
    let due = w.todos.leases().unwrap();
    let mut channel = Channel::with_gh(fake.project(), fake.gh().into(), TICK);
    read_before_lapse(&mut channel, &w.reports, &NoRail, &ctx, &due)
        .await
        .unwrap();
    assert_eq!(fake.listings().len(), 1, "one listing for the due lease");
    assert!(w.todos.advance(&ctx, MIN, &Away).unwrap().is_empty());
    assert_eq!(w.todos.lease(id).unwrap().unwrap().idle_ms, MIN);

    let lapsed = w.todos.advance(&ctx, LEASE_MS - MIN, &Away).unwrap();
    assert_eq!(lapsed.len(), 1, "no report waits, so it lapses");
}

#[tokio::test]
async fn hu12b_a_question_report_opens_the_question() {
    let w = World::new();
    let (id, hold) = w.held().await;
    let ask = json!({"type": "question", "text": "Which one?", "choices": ["A", "B"]});
    w.apply(id, &line(&hold, 1, ask)).await.unwrap();
    assert_eq!(
        w.todo(id).await["owner"],
        serde_json::to_value(Actor::user()).unwrap()
    );
    let thread = w.thread(id).await;
    assert_eq!(thread[0]["body"], "Which one?");
    assert_eq!(thread[0]["question"]["open"], true);
    assert_eq!(thread[0]["question"]["choices"], json!(["A", "B"]));
}

#[tokio::test]
async fn hu12b_a_capped_report_makes_the_user_owner() {
    let w = World::new();
    let (id, hold) = w.held().await;
    w.apply(id, &line(&hold, 1, json!({"type": "capped"})))
        .await
        .unwrap();
    assert_eq!(
        w.todo(id).await["owner"],
        serde_json::to_value(Actor::user()).unwrap()
    );
    assert_eq!(w.todo(id).await["done"], false);
}

#[tokio::test]
async fn hu12b_a_landed_report_marks_the_todo_done() {
    let w = World::new();
    let (id, hold) = w.held().await;
    w.apply(id, &line(&hold, 1, json!({"type": "landed"})))
        .await
        .unwrap();
    assert_eq!(w.todo(id).await["done"], true);
}

#[tokio::test]
async fn hu27_a_ready_report_tells_the_owner_once_it_applied() {
    let w = World::new();
    let (id, hold) = w.held().await;
    w.apply(
        id,
        &line(
            &hold,
            1,
            json!({"type": "ready", "branch": "hum/7", "base": "main", "title": "T", "body": "B"}),
        ),
    )
    .await
    .unwrap();
    let told = w.reports.take_told();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].todo, id);
    assert_eq!(told[0].holder, hum());
    assert_eq!(told[0].event, contracts::extension::TodoEvent::Ready);
    assert_eq!(told[0].ready.as_ref().unwrap().branch, "hum/7");
    assert_eq!(w.todo(id).await["done"], false);

    w.apply(
        id,
        &line(
            &hold,
            1,
            json!({"type": "ready", "branch": "hum/7", "base": "main", "title": "T", "body": "B"}),
        ),
    )
    .await
    .unwrap();
    assert!(w.reports.take_told().is_empty());
}
