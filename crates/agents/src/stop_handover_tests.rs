use serde_json::json;

use crate::StopRead;
use crate::tests::{Watched, owner_agents};

fn codex_agent() -> (Watched, crate::Agents) {
    let watched = Watched::named();
    rusqlite::Connection::open(watched._dir.path().join("agents.db"))
        .unwrap()
        .execute("UPDATE nodes SET engine = 'codex' WHERE id = 7013", [])
        .unwrap();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    (watched, agents)
}

fn stop(continued: bool) -> serde_json::Value {
    json!({"hook_event_name": "Stop", "turn_id": "t1", "stop_hook_active": continued})
}

#[tokio::test]
async fn ch1_only_a_running_codex_attempt_reads_its_stop() {
    let (_watched, agents) = codex_agent();
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)),
        StopRead::Turn(_)
    ));
    assert!(matches!(
        agents.read_stop("7013", "2", &stop(false)),
        StopRead::Off
    ));

    let watched = Watched::named();
    let agents = owner_agents(watched.shared.clone(), watched._dir.path());
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)),
        StopRead::Off
    ));
}

#[tokio::test]
async fn ch5_a_malformed_stop_turns_the_channel_off_for_the_attempt() {
    let (_watched, agents) = codex_agent();
    let bare = json!({"hook_event_name": "Stop", "turn_id": "t1"});
    assert!(matches!(
        agents.read_stop("7013", "1", &bare),
        StopRead::Malformed
    ));
    assert!(matches!(
        agents.read_stop("7013", "1", &stop(false)),
        StopRead::Off
    ));
}
