use std::sync::Arc;

use serde_json::{Value, json};

use super::hu26::github_manifest;
use crate::github::tests::{FAKE, fake_gh};
use crate::github_token::tests::SECRETS;

const PR: &str = r#"{"number":7,"url":"https://github.com/o/r/pull/7","title":"T","body":"B","state":"OPEN","isDraft":false,"autoMergeRequest":null,"headRefOid":"abc","mergedAt":null}"#;
const INSTALLATION_TOKEN: &str = "ghs_installation_token_value";

fn pem() -> String {
    let out = std::process::Command::new("openssl")
        .args(["genrsa", "-traditional", "2048"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

struct Setup {
    bin: tempfile::TempDir,
    _project: tempfile::TempDir,
    daemon: Arc<crate::Daemon>,
    host: super::super::Host,
}

fn setup(exchange: &str, named: bool) -> Setup {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let fake = fake_gh(
        bin.path(),
        &format!(
            r#"echo "$1 $2 tok=$GH_TOKEN" >> "$0.calls"
case "$*" in
*access_tokens*) {exchange};;
*installation*) echo 42;;
'pr create'*) echo "$*" > "$0.create"; echo https://github.com/o/r/pull/7;;
'pr view'*) echo '{PR}';;
'label list'*) echo '[{{"name":"grow"}}]';;
esac
exit 0"#
        ),
    );
    FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    if named {
        for (name, value) in [
            ("prAppClientId", "HUM_APP_ID"),
            ("prAppKeySecret", "HUM_APP_KEY"),
        ] {
            daemon
                .agents
                .set_extension_setting("hum", name, &json!(value))
                .unwrap();
        }
        SECRETS.with(|s| {
            let mut s = s.borrow_mut();
            s.insert("HUM_APP_ID".into(), "Iv1.abc".into());
            s.insert("HUM_APP_KEY".into(), pem());
        });
    }
    Setup {
        host: super::super::Host::new(bin.path().join("ext")),
        bin,
        _project: project,
        daemon,
    }
}

async fn create(s: &Setup, labels: &[&str]) -> Result<Value, rpc::RpcError> {
    let manifest = github_manifest(vec![contracts::extension::Capability::Github]);
    s.host
        .call(
            &s.daemon,
            &manifest,
            "github.prCreate",
            json!({"head":"b","base":"main","title":"T","body":"B","labels":labels}),
        )
        .await
}

fn calls(s: &Setup) -> String {
    std::fs::read_to_string(s.bin.path().join("gh.calls")).unwrap_or_default()
}

#[test]
fn hu97_the_settings_hold_secret_names_not_values() {
    let manifest: Value = serde_json::from_str(include_str!(
        "../../../../../extensions/hum/rup-extension.json"
    ))
    .unwrap();
    for name in ["prAppClientId", "prAppKeySecret"] {
        let decl = manifest["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|decl| decl["name"] == name)
            .unwrap();
        assert_eq!(
            (decl["type"].clone(), decl["default"].clone()),
            (json!("text"), json!(""))
        );
    }
}

#[tokio::test]
async fn hu97_a_named_app_token_opens_the_pull_request() {
    let s = setup(&format!("echo {INSTALLATION_TOKEN}"), true);
    let created = create(&s, &[]).await.unwrap();
    assert_eq!(created["number"], 7);
    assert!(
        calls(&s).contains(&format!("pr create tok={INSTALLATION_TOKEN}")),
        "{}",
        calls(&s)
    );
}

#[tokio::test]
async fn hu97_no_app_setting_opens_through_the_owners_gh() {
    let s = setup(&format!("echo {INSTALLATION_TOKEN}"), false);
    create(&s, &[]).await.unwrap();
    assert!(calls(&s).contains("pr create"));
    assert!(!calls(&s).contains("api "));
    assert!(!calls(&s).contains(INSTALLATION_TOKEN));
}

#[tokio::test]
async fn hu97_a_failed_exchange_opens_nothing() {
    let s = setup("echo 'Bad credentials' >&2; exit 1", true);
    let err = create(&s, &[]).await.unwrap_err();
    assert!(err.message.contains("prAppKeySecret"), "{}", err.message);
    assert!(err.message.contains("Bad credentials"), "{}", err.message);
    assert!(!calls(&s).contains("pr create"));
}

#[tokio::test]
async fn hu97_the_token_is_never_logged_or_returned() {
    let s = setup(&format!("echo {INSTALLATION_TOKEN}"), true);
    let created = create(&s, &["grow"]).await.unwrap();
    assert!(!created.to_string().contains(INSTALLATION_TOKEN));

    let failing = setup("echo \"$*\" >&2; exit 1", true);
    let err = create(&failing, &[]).await.unwrap_err();
    assert!(!err.message.contains("eyJ"), "{}", err.message);
}

#[tokio::test]
async fn hu98_the_creating_call_sets_the_labels_that_exist() {
    let s = setup("echo t", false);
    let created = create(&s, &["grow", "nope", "grow"]).await.unwrap();
    assert_eq!(created["missingLabels"], json!(["nope"]));
    let sent = std::fs::read_to_string(s.bin.path().join("gh.create")).unwrap();
    assert!(
        sent.contains("--label grow") && !sent.contains("nope"),
        "{sent}"
    );
}
