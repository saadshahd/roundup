use crate::{child_run, idle::idle, rupd_harness};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

const TEXT: &str = "the answer";

async fn working(run: &child_run::Run) {
    idle(run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"long"}}),
        )
        .await
        .unwrap();
}

async fn hang_up_after(run: &child_run::Run, method: &str, params: &Value) {
    let mut caller = tokio::net::UnixStream::connect(&run.daemon.socket)
        .await
        .unwrap();
    let line = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    caller
        .write_all(format!("{line}\n").as_bytes())
        .await
        .unwrap();
}

async fn held(run: &child_run::Run) -> Vec<Value> {
    run.user
        .request("message.list", json!({"to": run.child}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"] == TEXT)
        .cloned()
        .collect()
}

async fn first_saved(run: &child_run::Run) -> Value {
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            if let Some(first) = held(run).await.first() {
                break first.clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

async fn restarted(run: &mut child_run::Run) {
    run.daemon.leave_survivors();
    let _ = run.daemon.child.kill();
    let _ = run.daemon.child.wait();
    let _ = std::fs::remove_file(&run.daemon.socket);
    run.daemon = child_run::launch(run.dir.path(), run.data.path());
    run.user = std::sync::Arc::new(rpc::Client::connect(&run.daemon.socket).await.unwrap());
}

#[tokio::test]
async fn eo2c_a_prompt_resent_after_a_restart_is_typed_once() {
    let mut run = child_run::Run::start().await;
    working(&run).await;
    let prompt = json!({"id":run.child,"text":TEXT});
    hang_up_after(&run, "agent.prompt", &prompt).await;
    let first = first_saved(&run).await;
    restarted(&mut run).await;
    let again = run.user.request("agent.prompt", &prompt).await.unwrap();
    assert_eq!(again["message"], first["id"], "{again}");
    assert_eq!(held(&run).await.len(), 1);
    run.finish().await;
}

#[tokio::test]
async fn eo2c_a_message_resent_after_a_restart_is_one_message() {
    let mut run = child_run::Run::start().await;
    working(&run).await;
    let send = json!({"to":run.child,"kind":"note","body":TEXT});
    hang_up_after(&run, "message.send", &send).await;
    let first = first_saved(&run).await;
    restarted(&mut run).await;
    let again = run.user.request("message.send", &send).await.unwrap();
    assert_eq!(again["id"], first["id"], "{again}");
    assert_eq!(held(&run).await.len(), 1);
    run.finish().await;
}

#[tokio::test]
async fn eo2c_a_resend_after_a_restart_with_no_saved_row_runs_as_a_new_call() {
    let mut run = child_run::Run::start_with(|project| {
        let core_tmp = project.join("core-tmp");
        std::fs::create_dir_all(&core_tmp).unwrap();
        std::fs::write(core_tmp.join("herdr-core-persist"), "").unwrap();
        std::fs::write(project.join("order-submit"), "").unwrap();
    })
    .await;
    working(&run).await;
    restarted(&mut run).await;
    working(&run).await;
    let prompt = json!({"id":run.child,"text":TEXT});
    let again = run.user.request("agent.prompt", &prompt).await.unwrap();
    assert_eq!(again["waiting"], true, "{again}");
    assert_eq!(held(&run).await.len(), 1);
    let log = std::fs::read_to_string(run.data.path().join("rupd.log"))
        .or_else(|_| std::fs::read_to_string(run.dir.path().join("data/rupd.log")))
        .unwrap();
    assert!(
        log.contains("typed text may repeat: first call unsaved"),
        "{log}"
    );
    run.finish().await;
}
