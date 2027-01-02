use serde_json::json;

use crate::StopRead;
use crate::tests::{Watched, owner_agents};

fn agent_on(engine: &str) -> (Watched, crate::Agents) {
    let watched = Watched::named();
    rusqlite::Connection::open(watched._dir.path().join("agents.db"))
        .unwrap()
        .execute("UPDATE nodes SET engine = ?1 WHERE id = 7013", [engine])
        .unwrap();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    (watched, agents)
}

fn stop(continued: bool) -> serde_json::Value {
    json!({"hook_event_name": "Stop", "turn_id": "t1", "stop_hook_active": continued})
}

#[tokio::test]
async fn ch1_only_a_running_codex_attempt_reads_its_stop() {
    let (_watched, agents) = agent_on("codex");
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)).await,
        StopRead::Turn(_)
    ));
    assert!(matches!(
        agents.read_stop("7013", "2", &stop(false)).await,
        StopRead::Off
    ));

    let watched = Watched::named();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)).await,
        StopRead::Off
    ));
}

#[tokio::test]
async fn ch5_a_malformed_stop_turns_the_channel_off_for_the_attempt() {
    let (_watched, agents) = agent_on("codex");
    let bare = json!({"hook_event_name": "Stop", "turn_id": "t1"});
    assert!(matches!(
        agents.read_stop("7013", "1", &bare).await,
        StopRead::Malformed
    ));
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)).await,
        StopRead::Off
    ));
}

#[tokio::test]
async fn ah1_a_running_agy_attempt_reads_its_stop_through_agys_adapter() {
    let (_watched, agents) = agent_on("agy");
    let stop = json!({
        "hookEventName": "Stop",
        "conversationId": "ec0c9c1a-5b7e-4d3a-9f2e-1d6a7b8c9d01",
        "continuationActive": false,
    });
    let StopRead::Turn(turn) = agents.read_stop("7013", "1", &stop).await else {
        panic!("an agy Stop reads as no turn");
    };
    assert_eq!(turn.turn, "ec0c9c1a-5b7e-4d3a-9f2e-1d6a7b8c9d01");
}
