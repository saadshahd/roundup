use serde_json::json;

use crate::common::Fixture;

#[tokio::test]
async fn ay15_a_mode_restart_on_agy_accepts_a_family_level_model() {
    let f = Fixture::running("sleep 30");
    let id = f
        .call(
            "agent.createMode",
            json!({"name": "Review", "prompt": "review the diff"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let params = |model: &str| {
        serde_json::from_value(json!({
            "id": id, "request": "start", "engine": "agy", "model": model,
        }))
        .unwrap()
    };
    let (ctx, refused, accepted) = (
        f.ctx(),
        params("gemini-4-hydrogen-xhigh"),
        params("gemini-4-neon-high"),
    );
    let bound = std::time::Duration::from_secs(1);
    let err = f
        .agents
        .restart_mode(&ctx, &refused, "review the diff", bound)
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    let err = f
        .agents
        .restart_mode(&ctx, &accepted, "review the diff", bound)
        .await
        .unwrap_err();
    assert_ne!(err.code, rpc::code::INVALID_PARAMS, "{}", err.message);
}
