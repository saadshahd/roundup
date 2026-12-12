//! SH18, SH19 against a fake owner's Mac at the far end of a duplex Link.
use super::*;
use contracts::Kind;
use contracts::share::GuestAgent;
use std::sync::atomic::AtomicI64;
use tokio::io::{DuplexStream, duplex};

struct Owner {
    to_guest: DuplexStream,
    from_guest: tokio::io::Lines<BufReader<DuplexStream>>,
}

fn link() -> (Link, Owner) {
    let (guest_read, to_guest) = duplex(1 << 16);
    let (guest_write, owner_read) = duplex(1 << 16);
    let link = Link {
        read: Box::new(guest_read),
        write: Box::new(guest_write),
        hold: Box::new(()),
    };
    let owner = Owner {
        to_guest,
        from_guest: BufReader::new(owner_read).lines(),
    };
    (link, owner)
}

fn push(pad: &str, status: Kind) -> Value {
    let push = Push {
        snapshot: ShareSnapshot {
            workstream: "w1".into(),
            name: "Kitchen".into(),
            owner: "sam".into(),
            agents: vec![GuestAgent {
                name: "a".into(),
                status,
                login: "sam".into(),
                mac: "Sam's Mac".into(),
            }],
        },
        pads: vec![json!({"name": pad})],
        todos: vec![],
    };
    json!({"jsonrpc": "2.0", "method": "share.push", "params": push})
}

async fn silent(owner: &mut Owner) -> bool {
    tokio::time::timeout(
        std::time::Duration::from_millis(50),
        owner.from_guest.next_line(),
    )
    .await
    .is_err()
}

async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

#[tokio::test]
async fn sh18_the_copy_follows_the_owners_pushes() {
    let (link, mut owner) = link();
    let now = Arc::new(AtomicI64::new(1_000));
    let clock = Arc::clone(&now);
    let shared = Shared::serve(link, "sam", move || clock.load(Ordering::SeqCst));
    assert!(shared.copy().is_none());

    owner
        .to_guest
        .write_all(format!("{}\n", push("one", Kind::Working)).as_bytes())
        .await
        .unwrap();
    settle().await;
    now.store(1_000, Ordering::SeqCst);
    owner
        .to_guest
        .write_all(format!("{}\n", push("two", Kind::Idle)).as_bytes())
        .await
        .unwrap();
    settle().await;

    now.store(4_000, Ordering::SeqCst);
    let copy = shared.copy().expect("a push arrived");
    assert_eq!(copy.push.pads, vec![json!({"name": "two"})]);
    assert_eq!(copy.push.snapshot.agents[0].status, Kind::Idle);
    assert_eq!(copy.age_ms(now.load(Ordering::SeqCst)), 3_000);
    assert!(silent(&mut owner).await);
}

#[tokio::test]
async fn sh19_an_asleep_owner_gives_the_cause_and_nothing_queues() {
    let (link, mut owner) = link();
    let shared = Shared::serve(link, "sam", || 5);
    owner
        .to_guest
        .write_all(format!("{}\n", push("one", Kind::Idle)).as_bytes())
        .await
        .unwrap();
    settle().await;
    let Owner {
        to_guest,
        from_guest,
    } = owner;
    drop(to_guest);
    let mut owner = Owner {
        to_guest: duplex(1).0,
        from_guest,
    };
    settle().await;

    let err = shared
        .call("pad.write", json!({"name": "one"}))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "sam's Mac is unreachable (asleep or offline)"
    );
    assert_eq!(
        shared.copy().unwrap().push.pads,
        vec![json!({"name": "one"})]
    );
    assert!(shared.pending.lock().is_empty());
    // the owner's end of the Link sees no edit, now or later
    assert!(silent(&mut owner).await);
}

async fn request(owner: &mut Owner) -> (Value, Value, Value) {
    let line = owner.from_guest.next_line().await.unwrap().unwrap();
    let frame: Value = serde_json::from_str(&line).unwrap();
    (
        frame["method"].clone(),
        frame["params"].clone(),
        frame["id"].clone(),
    )
}

fn fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn sh18_join_dials_with_the_workstreams_one_client_key() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log");
    let pushed = dir.path().join("pushed");
    std::fs::write(&pushed, format!("{}\n", push("one", Kind::Idle))).unwrap();
    let tailcat = fake(
        dir.path(),
        "tailcat",
        &format!(
            r#"echo "$@" >> {log}
if [ "$1" = genkey ]; then touch "$4"; echo nodekey-$$; exit 0; fi
cat {pushed}
sleep 5"#,
            log = log.display(),
            pushed = pushed.display()
        ),
    );
    let tools = Tools {
        tailcat,
        ..Tools::default()
    };
    let keys = dir.path().join("keys");
    std::fs::create_dir(&keys).unwrap();

    let (shared, first) = join(&tools, "sam.tail:1", &keys, "w1", "sam", || 7)
        .await
        .unwrap();
    settle().await;
    assert_eq!(
        shared.copy().unwrap().push.pads,
        vec![json!({"name": "one"})]
    );
    let (_, again) = join(&tools, "sam.tail:1", &keys, "w1", "sam", || 7)
        .await
        .unwrap();
    assert_eq!(first, again);

    let key = keys.join("w1.tailcat-client");
    settle().await;
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(log.matches("genkey").count(), 1);
    assert_eq!(
        log.matches(&format!("--client-key {} sam.tail:1", key.display()))
            .count(),
        2
    );
}

#[tokio::test]
async fn sh18_knock_signs_the_challenge_in_the_knock_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let args = dir.path().join("args");
    let signed = dir.path().join("signed");
    let ssh_keygen = fake(
        dir.path(),
        "ssh-keygen",
        &format!(
            r#"echo "$@" > {}; cat > {}; echo SIGNATURE"#,
            args.display(),
            signed.display()
        ),
    );
    let tools = Tools {
        ssh_keygen,
        ..Tools::default()
    };
    let (link, mut owner) = link();
    let shared = Shared::serve(link, "sam", || 0);
    let pubkey = dir.path().join("id.pub");
    let guest = tokio::spawn(async move {
        shared
            .knock(&tools, "l", "nk", "login", &pubkey, |c| {
                format!("msg-{}", c.knock).into_bytes()
            })
            .await
    });
    let (method, params, id) = request(&mut owner).await;
    assert_eq!(method, "share.knock");
    assert_eq!(params, json!({"link": "l", "nodekey": "nk"}));
    owner
        .to_guest
        .write_all(
            format!(
                "{}\n",
                json!({"jsonrpc":"2.0","id":id,"result":{"knock":"k1","nonce":"n1","workstream":"w1","owner_key":"ok"}})
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let (method, params, id) = request(&mut owner).await;
    assert_eq!(method, "share.prove");
    assert_eq!(params["signature"], "SIGNATURE\n");
    assert_eq!(params["login"], "login");
    owner
        .to_guest
        .write_all(
            format!(
                "{}\n",
                json!({"jsonrpc":"2.0","id":id,"result":{"ok":true}})
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    assert_eq!(guest.await.unwrap().unwrap(), json!({"ok": true}));
    assert!(
        std::fs::read_to_string(args)
            .unwrap()
            .starts_with("-Y sign -n roundup-knock@1 -f")
    );
    assert_eq!(std::fs::read_to_string(signed).unwrap(), "msg-k1");
}
