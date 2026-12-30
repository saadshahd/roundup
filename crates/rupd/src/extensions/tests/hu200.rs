use super::hu26::github_manifest;
use super::*;

#[tokio::test]
async fn hu200_history_read_needs_the_allowed_capability() {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    let host = crate::extensions::Host::new(bin.path().join("ext"));
    let params = json!({"limit": 5});

    let refused = host
        .call(
            &daemon,
            &github_manifest(vec![contracts::extension::Capability::Github]),
            "history.read",
            params.clone(),
        )
        .await
        .unwrap_err();
    assert!(
        refused.message.contains("history capability"),
        "{refused:?}"
    );

    let page = host
        .call(
            &daemon,
            &github_manifest(vec![contracts::extension::Capability::History]),
            "history.read",
            params,
        )
        .await
        .unwrap();
    assert_eq!(page["asks"], json!([]));
    assert_eq!(page["engines"][0]["engine"], "claude-code");
    assert_eq!(page["engines"][0]["sessions"], 0);

    let none = host
        .call(
            &daemon,
            &github_manifest(vec![contracts::extension::Capability::History]),
            "history.read",
            json!({"limit": 0}),
        )
        .await
        .unwrap_err();
    assert_eq!(none.code, rpc::code::INVALID_PARAMS);
}
