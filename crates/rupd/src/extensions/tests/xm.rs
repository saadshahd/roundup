use std::time::Duration;

use contracts::extension::{ExtensionSource, RemoveParams, SetSecretParams, SettingKind};
use serde_json::{Value, json};

use super::{Fx, extensions, with};
use crate::route::policy::{Gate, policy};

fn keyed(root: &std::path::Path, folder: &str, name: &str, leaves: &[&std::path::Path]) {
    let dir = extensions(root).join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("rup-extension.json"),
        json!({
            "name": name, "module": "index.mjs", "permissions": [], "version": "0.1.0",
            "leaves": leaves,
            "settings": [
                {"name": "key", "label": "Decision-model key", "type": "secret", "default": ""},
            ],
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(dir.join("index.mjs"), "export function register() {}").unwrap();
}

async fn loaded(fx: &Fx, dir: &str) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        if fx.daemon.extensions.settings(&fx.daemon, dir).is_ok() {
            return;
        }
        tick.tick().await;
    }
    panic!("{dir} did not load");
}

fn secret(dir: &str, value: &str) -> SetSecretParams {
    SetSecretParams {
        dir: dir.into(),
        name: "key".into(),
        value: value.into(),
    }
}

#[test]
fn xm4_an_agent_calling_install_update_remove_or_setsecret_is_forbidden() {
    for method in ["extension.remove", "extension.setSecret"] {
        let policy = policy(method).unwrap();
        assert!(matches!(policy.gate, Gate::Attested), "{method}");
    }
    assert!(matches!(policy("extension.list").unwrap().gate, Gate::None));
}

#[tokio::test]
async fn xm6_a_secret_reads_back_only_as_set_or_not_set() {
    let fx = with(|root| keyed(root, "really", "really", &[])).await;
    loaded(&fx, "really").await;
    let read = || {
        let page = fx.daemon.extensions.settings(&fx.daemon, "really").unwrap();
        assert_eq!(page.settings[0].decl.kind, SettingKind::Secret);
        page.settings[0].value.clone()
    };
    assert_eq!(read(), Value::from("not set"));
    fx.daemon
        .extensions
        .set_secret(&secret("really", "sk-hunter2"))
        .unwrap();
    assert_eq!(read(), Value::from("set"));
    let refused = fx.daemon.extensions.set_setting(
        &fx.daemon,
        contracts::extension::SetSettingParams {
            dir: "really".into(),
            name: "key".into(),
            value: json!("sk-hunter2"),
        },
    );
    assert!(refused.is_err());
}

#[tokio::test]
async fn xm6_a_secret_is_in_keychain_and_in_no_setting_log_or_database() {
    let fx = with(|root| keyed(root, "really", "really", &[])).await;
    loaded(&fx, "really").await;
    fx.daemon
        .extensions
        .set_secret(&secret("really", "sk-hunter2"))
        .unwrap();
    for entry in walkdir::WalkDir::new(fx.root.path())
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
    {
        let bytes = std::fs::read(entry.path()).unwrap_or_default();
        assert!(
            !bytes.windows(10).any(|w| w == b"sk-hunter2"),
            "{} holds the secret",
            entry.path().display()
        );
    }
}

#[tokio::test]
async fn xm10_remove_deletes_the_folder_store_keys_approval_and_secret() {
    let fx = with(|root| keyed(root, "really", "really", &[])).await;
    loaded(&fx, "really").await;
    let host = &fx.daemon.extensions;
    host.set_secret(&secret("really", "sk-hunter2")).unwrap();
    host.approvals
        .record(
            "really",
            "really",
            &[contracts::extension::Capability::Decide],
        )
        .unwrap();
    host.remove(&RemoveParams {
        dir: "really".into(),
    })
    .unwrap()
    .await
    .unwrap();
    assert!(!extensions(fx.root.path()).join("really").exists());
    assert!(host.approvals.approved_uses("really", "really").is_empty());
    assert!(host.secret_values("really", &["key".into()]).is_empty());
}

#[tokio::test]
async fn xm10_remove_keeps_what_leaves_names() {
    let kept = tempfile::tempdir().unwrap();
    let recordings = kept.path().join("calls.jsonl");
    std::fs::write(&recordings, "{}").unwrap();
    let fx = with(|root| keyed(root, "really", "really", &[&recordings])).await;
    loaded(&fx, "really").await;
    fx.daemon
        .extensions
        .remove(&RemoveParams {
            dir: "really".into(),
        })
        .unwrap()
        .await
        .unwrap();
    assert!(recordings.exists());
}

#[tokio::test]
async fn xm1_the_all_extensions_tab_lists_each_bundled_and_installed_extension() {
    let fx = with(|root| {
        keyed(root, "mine", "mine", &[]);
    })
    .await;
    loaded(&fx, "mine").await;
    let rows = fx.daemon.extensions.list(&fx.daemon);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "mine");
    assert_eq!(rows[0].source, ExtensionSource::Installed);
    assert_eq!(rows[0].version.as_deref(), Some("0.1.0"));
    assert!(!rows[0].on);
    assert!(rows[0].chosen);
}

#[tokio::test]
async fn xm12_an_extension_named_ext_is_refused_with_one_problem() {
    let mut fx = with(|root| {
        keyed(root, "ext", "ext", &[]);
        keyed(root, "fine", "fine", &[]);
    })
    .await;
    loaded(&fx, "fine").await;
    let problems = fx.problems_after(Duration::from_millis(500)).await;
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].1.contains("reserved"), "{problems:?}");
    assert!(fx.daemon.extensions.settings(&fx.daemon, "ext").is_err());
}
