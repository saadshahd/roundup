use super::*;
use std::os::unix::fs::PermissionsExt;

fn fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

const PUSH: &str = r#"{"jsonrpc":"2.0","method":"share.push","params":{"snapshot":{"workstream":"w1","name":"Kitchen","owner":"sam","agents":[{"name":"a","status":"idle","login":"sam","mac":"Sam\\u0027s Mac"}]},"pads":[],"todos":[]}}"#;

fn tools(dir: &Path, owner: &str) -> Tools {
    Tools {
        tailcat: fake(
            dir,
            "tailcat",
            &format!(
                r#"if [ "$1" = genkey ]; then [ "$3" = --key ] || {{ echo "genkey: parse args: \"$3\": unknown flag" >&2; exit 1; }}; touch "$4"; echo nodekey; exit 0; fi
[ "$1" = --key ] || {{ echo "tailcat: parse args: \"$1\": unknown flag" >&2; exit 1; }}
echo '{PUSH}'
{owner}"#
            ),
        ),
        ssh_keygen: fake(dir, "ssh-keygen", "cat >/dev/null; echo SIGNATURE"),
        ssh_add: fake(dir, "ssh-add", "echo 'ssh-ed25519 AAAAkey me@mac'"),
        gh: fake(
            dir,
            "gh",
            r#"if [ "$2" = user ]; then echo alex; else echo 'ssh-ed25519 AAAAkey'; fi"#,
        ),
        ..Tools::default()
    }
}

const ANSWERS: &str = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"knock":"k","nonce":"n","workstream":"w1","owner_key":"ok"}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{}}'"#;

async fn until(opened: &Opened, link: &str, state: OpenState) -> OpenKnock {
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        ticks.tick().await;
        let knock = opened
            .entries
            .lock()
            .get(link)
            .unwrap()
            .knock
            .lock()
            .clone();
        if knock.state == state {
            return knock;
        }
    }
    panic!(
        "the Knock never reached {state:?}: {:?}",
        opened.entries.lock().get(link).unwrap().knock.lock()
    );
}

#[tokio::test]
async fn sh18_open_proves_waits_and_the_copy_follows_the_owner() {
    let dir = tempfile::tempdir().unwrap();
    let owner = format!(
        "{ANSWERS}\nread l; echo '{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{{}}}}'\nsleep 5"
    );
    let opened = Opened::new(tools(dir.path(), &owner), || 42);
    let link = "sam.tail:1/abc123";
    let first = opened.open(dir.path(), link).unwrap();
    assert_eq!(first.state, OpenState::Proving);
    assert_eq!(opened.open(dir.path(), link).unwrap().link, link);

    let done = until(&opened, link, OpenState::Accepted).await;
    assert_eq!(done.key.as_deref(), Some("AAAAkey"));
    assert_eq!(done.words.as_ref().map(Vec::len), Some(4));

    let copy = opened.copy(link).unwrap();
    assert_eq!(copy.snapshot.agents[0].mac, "Sam's Mac");
    assert_eq!(copy.at, 42);
    assert!(copy.up);
}

#[tokio::test]
async fn sh18_cancel_ends_a_waiting_knock() {
    let dir = tempfile::tempdir().unwrap();
    let owner = format!("{ANSWERS}\nsleep 5");
    let opened = Opened::new(tools(dir.path(), &owner), || 0);
    let link = "sam.tail:1/abc123";
    opened.open(dir.path(), link).unwrap();
    until(&opened, link, OpenState::Waiting).await;

    let cancelled = opened.withdraw(link).unwrap();
    assert_eq!(cancelled.state, OpenState::Cancelled);
    assert!(opened.copy(link).is_err());
    assert_eq!(opened.withdraw(link).unwrap().state, OpenState::Cancelled);
}

#[tokio::test]
async fn sh19_a_failed_edit_through_a_dead_link_reads_the_cause() {
    let dir = tempfile::tempdir().unwrap();
    let owner = format!(
        "{ANSWERS}\nread l; echo '{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{{}}}}'\nsleep 1"
    );
    let opened = Opened::new(tools(dir.path(), &owner), || 9);
    let link = "sam.tail:1/abc123";
    opened.open(dir.path(), link).unwrap();
    until(&opened, link, OpenState::Accepted).await;
    tokio::time::sleep(Duration::from_millis(1300)).await;

    let error = opened
        .edit(link, "pad.write", json!({"name": "notes"}))
        .await
        .unwrap_err();
    assert_eq!(
        error.message,
        "sam's Mac is unreachable (asleep or offline)"
    );
    let copy = opened.copy(link).unwrap();
    assert!(!copy.up);
    assert_eq!((copy.snapshot.name.as_str(), copy.at), ("Kitchen", 9));
}

#[tokio::test]
async fn sh18_an_edit_goes_to_the_owner_and_only_a_listed_method() {
    let dir = tempfile::tempdir().unwrap();
    let owner = format!(
        "{ANSWERS}\nread l; echo '{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{{}}}}'\nread l; echo '{{\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{{\"ok\":true}}}}'\nsleep 5"
    );
    let opened = Opened::new(tools(dir.path(), &owner), || 9);
    let link = "sam.tail:1/abc123";
    opened.open(dir.path(), link).unwrap();
    until(&opened, link, OpenState::Accepted).await;

    let done = opened.edit(link, "todo.update", json!({})).await.unwrap();
    assert_eq!(done, json!({"ok": true}));
    let refused = opened
        .edit(link, "share.stop", json!({}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::METHOD_NOT_FOUND);
}
