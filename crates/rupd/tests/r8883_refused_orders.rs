use crate::child_run;
use std::sync::Arc;
use std::time::Duration;

use child_run::Run;
use rpc::Client;
use serde_json::{Value, json};

struct Order {
    run: Run,
    door: String,
    caller: Arc<Client>,
    child: String,
}

fn fault(run: &Run) -> std::path::PathBuf {
    run.dir.path().join("messages-fault")
}

async fn until<T>(what: &str, mut probe: impl AsyncFnMut() -> Option<T>) -> T {
    let mut beat = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            beat.tick().await;
            if let Some(found) = probe().await {
                return found;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never saw {what}"))
}

async fn caller_for(run: &Run, door: &str) -> Arc<Client> {
    let caller = Arc::new(Client::connect(&run.daemon.socket).await.unwrap());
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door}}),
        )
        .await
        .unwrap();
    caller
}

async fn spawn_refused(pause_ms: u32, core_outlives_daemon: bool) -> Order {
    let run = Run::start_with(|dir| {
        std::fs::write(dir.join("order-pause-ms"), pause_ms.to_string()).unwrap();
        if core_outlives_daemon {
            std::fs::create_dir_all(dir.join("core-tmp")).unwrap();
            std::fs::write(dir.join("core-tmp/herdr-core-persist"), "").unwrap();
        }
    })
    .await;
    run.user
        .request("project.setMcp", json!({"on":false}))
        .await
        .unwrap();
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    std::fs::write(fault(&run), "message.send").unwrap();
    let group = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let door = run
        .user
        .request("rail.startDoor", json!({"id":group["id"]}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let caller = caller_for(&run, &door).await;
    let child = caller
        .request(
            "agent.spawn",
            json!({"name":"ordered child","cwd":run.dir.path(),"role":"job","order":{"kind":"work","ask":"port the parser","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    Order {
        run,
        door,
        caller,
        child,
    }
}

impl Order {
    async fn restart(&mut self) {
        self.run.daemon.leave_survivors();
        let _ = self.run.daemon.child.kill();
        let _ = self.run.daemon.child.wait();
        let _ = std::fs::remove_file(&self.run.daemon.socket);
        self.run.daemon = child_run::launch(self.run.dir.path(), self.run.data.path());
        self.run.user = Arc::new(Client::connect(&self.run.daemon.socket).await.unwrap());
        self.caller = caller_for(&self.run, &self.door).await;
    }

    fn alter(&self, sql: &str) {
        let project = std::fs::read_dir(self.run.data.path().join("projects"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        rusqlite::Connection::open(project.path().join("project.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    async fn delivery(&self) -> Value {
        let instructions = self
            .run
            .user
            .request("agent.instructions", json!({"id":self.child}))
            .await
            .unwrap();
        instructions["deliveries"][0].clone()
    }

    async fn until_state(&self, state: &str) -> Value {
        until(state, async || {
            Some(self.delivery().await).filter(|d| d["state"] == state)
        })
        .await
    }

    fn received(&self) -> usize {
        std::fs::read_to_string(
            self.run
                .dir
                .path()
                .join(format!("received-{}.jsonl", self.child)),
        )
        .map_or(0, |text| text.lines().count())
    }

    async fn parent_notes(&self) -> usize {
        let listed = self
            .run
            .user
            .request("message.list", json!({"to":self.door}))
            .await
            .unwrap();
        listed
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| {
                m["body"]
                    .as_str()
                    .is_some_and(|b| b.contains("[undelivered]"))
            })
            .count()
    }
}

#[tokio::test]
async fn r8883a_a_refused_first_write_is_retried_and_lands_once() {
    let order = spawn_refused(1000, false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(order.delivery().await["state"], "prepared");
    assert_eq!(order.received(), 0);
    std::fs::remove_file(fault(&order.run)).unwrap();
    order.until_state("submitted").await;
    until("the order in the session", async || {
        Some(()).filter(|()| order.received() == 1)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(order.received(), 1, "the session holds the order once");
}

#[tokio::test]
async fn r8883a_a_restart_between_the_failure_and_the_retry_lands_the_order_once() {
    let mut order = spawn_refused(1000, true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(order.delivery().await["state"], "prepared");
    order.restart().await;
    std::fs::remove_file(fault(&order.run)).unwrap();
    order.until_state("submitted").await;
    until("the order in the session", async || {
        Some(()).filter(|()| order.received() == 1)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(order.received(), 1, "the session holds the order once");
    order
        .run
        .user
        .request("agent.stop", json!({"id":order.child}))
        .await
        .unwrap();
}

#[tokio::test]
async fn r8883d_a_try_that_could_not_be_counted_does_not_end_the_tries() {
    let order = spawn_refused(200, false).await;
    order.until_state("prepared").await;
    order.alter(
        "CREATE TRIGGER full BEFORE UPDATE OF tries ON instruction_deliveries
         BEGIN SELECT RAISE(FAIL,'database or disk is full'); END;",
    );
    tokio::time::sleep(Duration::from_millis(600)).await;
    std::fs::remove_file(fault(&order.run)).unwrap();
    order.until_state("submitted").await;
}

#[tokio::test]
async fn r8883d_an_order_never_handed_over_is_handed_over_after_a_restart() {
    let mut order = spawn_refused(60_000, true).await;
    order.until_state("prepared").await;
    order.alter("UPDATE instruction_deliveries SET tries=0");
    std::fs::remove_file(fault(&order.run)).unwrap();
    order.restart().await;
    order.until_state("submitted").await;
    assert_eq!(order.received(), 1, "the session holds the order once");
    order
        .run
        .user
        .request("agent.stop", json!({"id":order.child}))
        .await
        .unwrap();
}

#[tokio::test]
async fn r8883b_an_order_refused_after_its_retries_shows_in_the_parents_digest() {
    let order = spawn_refused(50, false).await;
    let delivery = order.until_state("refused").await;
    let cause = delivery["cause"].as_str().unwrap().to_owned();
    assert!(!cause.is_empty());
    assert_eq!(order.received(), 0);
    std::fs::remove_file(fault(&order.run)).unwrap();
    let entry = until("the digest line", async || {
        let digest = order
            .caller
            .request("agent.digest", json!({"id":order.door}))
            .await
            .unwrap();
        let entry = digest["children"][0].clone();
        entry["last"]
            .as_str()
            .is_some_and(|last| last.starts_with("order not delivered:"))
            .then_some(entry)
    })
    .await;
    assert!(entry["last"].as_str().unwrap().contains(&cause));
    until("the parent's Message", async || {
        (order.parent_notes().await > 0).then_some(())
    })
    .await;
    let mut order = order;
    order.restart().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        order.parent_notes().await,
        1,
        "one Message across a restart"
    );
}
