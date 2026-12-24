use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::tests::{ask, daemon_in};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pv11667c_a_request_replies_after_a_busy_view_holds_its_write() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    let created = json!({"id":1,"method":"rail.createWorkstream","params":{"name":"gone"}});
    let id = ask(&daemon, &created.to_string()).await["result"]["id"].clone();
    let (taken, taking) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let holder = Arc::clone(&daemon);
    let publisher = std::thread::spawn(move || {
        let publishing = holder.agents.hold_publishing();
        taken.send(()).unwrap();
        let _ = released.recv();
        drop(publishing);
    });
    taking.recv().unwrap();
    let asked = Arc::clone(&daemon);
    let mut removal = tokio::spawn(async move {
        let remove = json!({"id":2,"method":"rail.remove","params":{"id":id.clone()}});
        (id, ask(&asked, &remove.to_string()).await)
    });
    let early = tokio::time::timeout(Duration::from_millis(500), &mut removal).await;
    let (id, reply) = match early {
        Ok(joined) => joined.unwrap(),
        Err(_) => {
            release.send(()).unwrap();
            removal.await.unwrap()
        }
    };
    assert!(reply.get("error").is_none(), "{reply}");
    let tree = ask(&daemon, &json!({"id":3,"method":"rail.tree"}).to_string()).await;
    drop(release);
    publisher.join().unwrap();
    assert!(
        !tree["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == id),
        "{tree}"
    );
}
