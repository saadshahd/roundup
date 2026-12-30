use super::hu26::github_manifest;
use super::*;
use contracts::extension::Capability;

fn manifest(
    permissions: &[&str],
    granted: Vec<Capability>,
) -> crate::extensions::manifest::Manifest {
    let mut manifest = github_manifest(granted);
    manifest.permissions = permissions.iter().map(|own| (*own).to_owned()).collect();
    manifest
}

fn params(items: Vec<Value>, choices: usize) -> Value {
    let choices: Vec<String> = (0..choices).map(|n| format!("c{n}")).collect();
    json!({"question": "which?", "choices": choices, "items": items})
}

#[tokio::test]
async fn hu201_permissions_are_checked() {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    let host = crate::extensions::Host::new(bin.path().join("ext"));
    let asks = params(vec![json!({"ask": "s1"})], 2);

    let no_permission = host
        .call(
            &daemon,
            &manifest(&[], vec![Capability::History]),
            "models.choose",
            asks.clone(),
        )
        .await
        .unwrap_err();
    assert!(
        no_permission.message.contains("permission `models`"),
        "{no_permission:?}"
    );

    let no_capability = host
        .call(
            &daemon,
            &manifest(&["models"], Vec::new()),
            "models.choose",
            asks.clone(),
        )
        .await
        .unwrap_err();
    assert!(
        no_capability.message.contains("history capability"),
        "{no_capability:?}"
    );

    let unknown = host
        .call(
            &daemon,
            &manifest(&["models"], vec![Capability::History]),
            "models.choose",
            asks,
        )
        .await
        .unwrap_err();
    assert_eq!(unknown.code, rpc::code::INVALID_PARAMS);
    assert!(unknown.message.contains("no ask s1"), "{unknown:?}");
}

#[tokio::test]
async fn hu201_the_limits_refuse() {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    let host = crate::extensions::Host::new(bin.path().join("ext"));
    let own = manifest(&["models"], Vec::new());
    let text = |n: usize| {
        (0..n)
            .map(|at| json!({"text": format!("t{at}")}))
            .collect::<Vec<_>>()
    };
    for refused in [
        params(text(21), 2),
        params(text(1), 25),
        params(Vec::new(), 2),
        params(text(1), 0),
    ] {
        let err = host
            .call(&daemon, &own, "models.choose", refused)
            .await
            .unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS, "{err:?}");
    }
    let both = params(vec![json!({"text": "t", "ask": "a"})], 2);
    let with_history = manifest(&["models"], vec![Capability::History]);
    let err = host
        .call(&daemon, &with_history, "models.choose", both)
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS, "{err:?}");
}
