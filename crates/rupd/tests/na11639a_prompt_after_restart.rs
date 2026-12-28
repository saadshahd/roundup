use crate::{child_run, idle::idle, rupd_harness};
use serde_json::json;

async fn restarted(run: &mut child_run::Run) {
    run.daemon.leave_survivors();
    let _ = run.daemon.child.kill();
    let _ = run.daemon.child.wait();
    let _ = std::fs::remove_file(&run.daemon.socket);
    run.daemon = child_run::launch(run.dir.path(), run.data.path());
    run.user = std::sync::Arc::new(rpc::Client::connect(&run.daemon.socket).await.unwrap());
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == run.child)
        .unwrap();
    run.terminal = node["terminal_id"].clone();
    assert!(!run.terminal.is_null(), "{node}");
}

async fn survivor() -> child_run::Run {
    child_run::Run::start_with(|project| {
        let core_tmp = project.join("core-tmp");
        std::fs::create_dir_all(&core_tmp).unwrap();
        std::fs::write(core_tmp.join("herdr-core-persist"), "").unwrap();
        std::fs::write(project.join("order-submit"), "").unwrap();
    })
    .await
}

fn written(screen: &str, text: &str) -> usize {
    let bytes: Vec<u8> = screen
        .split("BYTE:")
        .skip(1)
        .filter_map(|chunk| u8::from_str_radix(chunk.get(..2)?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).matches(text).count()
}

#[tokio::test]
async fn na11639a_a_prompt_to_a_reattached_idle_agent_is_accepted() {
    let mut run = survivor().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    restarted(&mut run).await;
    idle(&run).await;
    let reply = run
        .user
        .request(
            "agent.prompt",
            json!({"id":run.child,"text":"after the restart"}),
        )
        .await
        .unwrap();
    assert!(reply.get("waiting").is_none_or(|w| w.is_null()), "{reply}");
    assert_eq!(
        written(&run.screen().await, "after the restart"),
        1,
        "typed once"
    );
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == run.child && node["status_revision"] != "1"),
        "UserPromptSubmit was not received: {tree}"
    );
    run.finish().await;
}
#[tokio::test]
async fn na11639a_a_prompt_to_a_reattached_working_agent_is_queued() {
    let mut run = survivor().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    restarted(&mut run).await;
    idle(&run).await;
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"long"}}),
        )
        .await
        .unwrap();
    let reply = run
        .user
        .request(
            "agent.prompt",
            json!({"id":run.child,"text":"after the restart"}),
        )
        .await
        .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    run.finish().await;
}
