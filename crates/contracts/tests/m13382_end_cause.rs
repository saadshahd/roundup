use contracts::agent::EndedBy;
use serde_json::json;

#[test]
fn m13382_known_end_causes_round_trip_unchanged() {
    for name in [
        "user_stop",
        "agent_exit",
        "guard",
        "host_died",
        "app_quit",
        "daemon_restart",
        "asleep",
    ] {
        let by: EndedBy = serde_json::from_value(json!(name)).unwrap();
        assert_ne!(by, EndedBy::Unknown, "{name}");
        assert_eq!(serde_json::to_value(by).unwrap(), json!(name));
    }
    let idle: EndedBy = serde_json::from_value(json!("idle")).unwrap();
    assert_eq!(idle, EndedBy::Asleep);
    let napping: EndedBy = serde_json::from_value(json!("napping")).unwrap();
    assert_eq!(napping, EndedBy::Unknown);
    assert_eq!(serde_json::to_value(napping).unwrap(), json!("unknown"));
}
