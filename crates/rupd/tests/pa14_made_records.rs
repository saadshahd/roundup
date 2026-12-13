#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use contracts::Actor;
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const DAY: i64 = 86_400_000;

fn ctx(actor: Actor) -> Ctx {
    Ctx {
        actor,
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    }
}

fn made(db: &Connection, id: &str, target: Value) {
    let record = json!({"id": id, "target": target}).to_string();
    db.execute(
        "INSERT INTO deliverables(id,maker,publication_key,request,record) VALUES(?1,'m',?1,'{}',?2)",
        rusqlite::params![id, record],
    )
    .unwrap();
}

fn pad_target(incarnation: &str) -> Value {
    json!({"kind": "pad", "name": "x", "incarnation": incarnation, "revision": 1, "length": 1, "sha256": "s"})
}

fn live(db: &Connection) -> Vec<String> {
    let mut stmt = db
        .prepare("SELECT id FROM deliverables WHERE removed = 0 ORDER BY id")
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

struct World {
    dir: tempfile::TempDir,
    pads: Pads,
    now: Arc<AtomicI64>,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let now = Arc::new(AtomicI64::new(1_000 * DAY));
    let clock = Arc::clone(&now);
    let pads = Pads::open(dir.path(), Bus::new())
        .unwrap()
        .with_clock(move || clock.load(Ordering::SeqCst));
    World { dir, pads, now }
}

impl World {
    async fn call(&self, actor: Actor, method: &str, params: Value) -> Value {
        self.pads.call(&ctx(actor), method, params).await.unwrap()
    }

    async fn pad_made(&self, db: &Connection, name: &str) -> String {
        let pad = self
            .call(
                Actor::user(),
                "pad.create",
                json!({"name": name, "text": "x"}),
            )
            .await;
        let incarnation = pad["incarnation"].as_str().unwrap().to_owned();
        made(db, &format!("made-{name}"), pad_target(&incarnation));
        incarnation
    }
}

#[tokio::test]
async fn pa14_a_pad_deletion_of_any_cause_removes_its_made_records_in_one_transaction() {
    let w = world();
    let db = storage::connect(w.dir.path()).unwrap();
    for name in ["user", "daemon", "settled", "expired"] {
        w.pad_made(&db, name).await;
    }
    w.pad_made(&db, "stays").await;
    w.call(
        Actor::user(),
        "pad.keep",
        json!({"name": "stays", "kept": true}),
    )
    .await;
    w.pads
        .set_home(&ctx(Actor::user()), "settled", Some("ws".into()))
        .await
        .unwrap();

    w.call(
        Actor::user(),
        "pad.delete",
        json!({"name": "user", "operation": "o1"}),
    )
    .await;
    assert!(!live(&db).contains(&"made-user".to_owned()));
    w.call(
        Actor::daemon(),
        "pad.delete",
        json!({"name": "daemon", "operation": "o2"}),
    )
    .await;
    assert!(!live(&db).contains(&"made-daemon".to_owned()));
    w.pads
        .settle(&ctx(Actor::user()), "ws", w.now.load(Ordering::SeqCst))
        .unwrap();
    assert!(!live(&db).contains(&"made-settled".to_owned()));
    w.now.fetch_add(14 * DAY, Ordering::SeqCst);
    w.pads.expire(&ctx(Actor::user())).unwrap();

    assert_eq!(live(&db), ["made-stays"]);
}

#[tokio::test]
async fn pa14_pad_restore_brings_the_pad_and_its_made_records_back() {
    let w = world();
    let db = storage::connect(w.dir.path()).unwrap();
    w.pad_made(&db, "notes").await;
    w.pad_made(&db, "other").await;
    let deleted = w
        .call(
            Actor::user(),
            "pad.delete",
            json!({"name": "notes", "operation": "o1"}),
        )
        .await;
    assert_eq!(live(&db), ["made-other"]);

    w.call(
        Actor::user(),
        "pad.restore",
        json!({"project": deleted["project"], "operation": "o1"}),
    )
    .await;

    assert_eq!(live(&db), ["made-notes", "made-other"]);
}

#[tokio::test]
async fn pa14_a_file_or_url_made_record_stays_when_a_pad_leaves() {
    let w = world();
    let db = storage::connect(w.dir.path()).unwrap();
    made(
        &db,
        "file",
        json!({"kind": "file", "path": "a.txt", "length": 1, "sha256": "s"}),
    );
    made(
        &db,
        "url",
        json!({"kind": "external", "url": "https://example.com", "availability": "not-checked"}),
    );
    w.pad_made(&db, "notes").await;

    w.call(
        Actor::user(),
        "pad.delete",
        json!({"name": "notes", "operation": "o1"}),
    )
    .await;

    assert_eq!(live(&db), ["file", "url"]);
}

#[tokio::test]
async fn pa14_the_first_start_removes_made_records_of_gone_pads_only_and_runs_once() {
    let dir = tempfile::tempdir().unwrap();
    let before = storage::migrations();
    let mut old = Connection::open(dir.path().join("project.db")).unwrap();
    let last = before.len() - 1;
    rusqlite_migration::Migrations::from_slice(&before[..last])
        .to_latest(&mut old)
        .unwrap();
    for name in ["gone", "here"] {
        old.execute(
            "INSERT INTO pads(key,name,text,updated_at,revision,visibility,position) VALUES(?1,?1,'',0,1,'shown',1)",
            [name],
        )
        .unwrap();
    }
    old.execute("DELETE FROM pads WHERE key='gone'", [])
        .unwrap();
    let incarnation = |name: &str| -> String {
        old.query_row(
            "SELECT incarnation FROM pad_sources WHERE pad_key=?1 OR (pad_key IS NULL AND incarnation=1)",
            [name],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
        .to_string()
    };
    let (gone, here) = (incarnation("gone"), incarnation("here"));
    assert_ne!(gone, here);
    made(&old, "of-gone", pad_target(&gone));
    made(&old, "of-here", pad_target(&here));
    made(
        &old,
        "file",
        json!({"kind": "file", "path": "a.txt", "length": 1, "sha256": "s"}),
    );
    drop(old);

    let db = storage::connect(dir.path()).unwrap();
    assert_eq!(live(&db), ["file", "of-here"]);

    made(&db, "later", pad_target(&gone));
    drop(db);
    let db = storage::connect(dir.path()).unwrap();
    assert_eq!(live(&db), ["file", "later", "of-here"]);
}
