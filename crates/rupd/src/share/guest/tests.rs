//! SH18, SH19 against a fake owner's Mac at the far end of a duplex Link.
use super::open::Opened;
use super::*;
use contracts::Kind;
use contracts::share::{GuestAgent, OpenKnock, OpenState};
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

#[tokio::test(start_paused = true)]
async fn sh47_a_silent_owner_fails_the_edit_within_the_bound() {
    let (link, mut owner) = link();
    let shared = Shared::serve(link, "sam", || 7_000);
    let started = tokio::time::Instant::now();
    let (sent, answered) = tokio::join!(
        request(&mut owner),
        tokio::time::timeout(
            ANSWER_WAIT + Duration::from_secs(1),
            shared.call("todo.create", json!({"title": "t"})),
        )
    );
    let err = answered
        .expect("the call ends within the bound")
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "sam's Mac is unreachable (asleep or offline)"
    );
    assert!(started.elapsed() <= ANSWER_WAIT);
    assert!(shared.pending.lock().is_empty());
    let deadline = 7_000 + i64::try_from(RUN_BY.as_millis()).unwrap();
    assert_eq!(sent.3, json!(deadline));
}

#[tokio::test(start_paused = true)]
async fn sh47_a_late_answer_is_dropped_and_nothing_applies_later() {
    let (link, mut owner) = link();
    let shared = Shared::serve(link, "sam", || 7_000);
    let (late, failed) = tokio::join!(
        request(&mut owner),
        shared.call("todo.create", json!({"title": "late"}))
    );
    assert!(matches!(failed, Err(EditError::Unreachable(_))));
    let answer = |id: &Value, title: &str| {
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "id": id, "result": {"title": title}})
        )
    };
    owner
        .to_guest
        .write_all(answer(&late.2, "late").as_bytes())
        .await
        .unwrap();
    let (next, answered) = tokio::join!(
        async {
            let next = request(&mut owner).await;
            owner
                .to_guest
                .write_all(answer(&next.2, "next").as_bytes())
                .await
                .unwrap();
            next
        },
        shared.call("todo.create", json!({"title": "next"}))
    );
    assert_ne!(next.2, late.2);
    assert_eq!(answered.unwrap()["title"], "next");
    assert!(shared.pending.lock().is_empty());
}

async fn second_call_deadline(skew: i64) -> (Value, Value) {
    let (link, mut owner) = link();
    let now = Arc::new(AtomicI64::new(100_000));
    let clock = Arc::clone(&now);
    let shared = Shared::serve(link, "sam", move || clock.load(Ordering::SeqCst));
    let answering = async {
        let first = request(&mut owner).await;
        let at = 100_000 + skew;
        let line = json!({"jsonrpc": "2.0", "id": first.2, "result": {}, "at": at});
        owner
            .to_guest
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
        let first_deadline = first.3;
        let second = request(&mut owner).await;
        (first_deadline, second.3)
    };
    let calls = async {
        shared.call("todo.create", json!({})).await.unwrap();
        let _ = tokio::time::timeout(
            Duration::from_millis(200),
            shared.call("todo.create", json!({})),
        )
        .await;
    };
    let (deadlines, ()) = tokio::join!(answering, calls);
    deadlines
}

#[tokio::test]
async fn sh48_a_guest_clock_a_minute_behind_still_runs_the_edit() {
    let run_by = i64::try_from(RUN_BY.as_millis()).unwrap();
    let (first, second) = second_call_deadline(60_000).await;
    assert_eq!(first, json!(100_000 + run_by));
    assert_eq!(second, json!(160_000 + run_by));
}

#[tokio::test]
async fn sh48_a_guest_clock_a_minute_ahead_still_refuses_a_late_call() {
    let run_by = i64::try_from(RUN_BY.as_millis()).unwrap();
    let (_, second) = second_call_deadline(-60_000).await;
    assert_eq!(second, json!(40_000 + run_by));
}

#[tokio::test]
async fn sh48_a_new_link_starts_at_offset_zero() {
    let run_by = i64::try_from(RUN_BY.as_millis()).unwrap();
    let (first, _) = second_call_deadline(60_000).await;
    assert_eq!(first, json!(100_000 + run_by));
    let (link, mut owner) = link();
    let shared = Shared::serve(link, "sam", || 100_000);
    let (sent, _) = tokio::join!(
        request(&mut owner),
        tokio::time::timeout(
            Duration::from_millis(100),
            shared.call("todo.create", json!({}))
        )
    );
    assert_eq!(sent.3, json!(100_000 + run_by));
}

async fn request(owner: &mut Owner) -> (Value, Value, Value, Value) {
    let line = owner.from_guest.next_line().await.unwrap().unwrap();
    let frame: Value = serde_json::from_str(&line).unwrap();
    (
        frame["method"].clone(),
        frame["params"].clone(),
        frame["id"].clone(),
        frame["deadline"].clone(),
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
if [ "$1" = genkey ]; then [ "$3" = --key ] || {{ echo "genkey: parse args: \"$3\": unknown flag" >&2; exit 1; }}; touch "$4"; echo nodekey-$$; exit 0; fi
[ "$1" = --key ] || {{ echo "tailcat: parse args: \"$1\": unknown flag" >&2; exit 1; }}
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

    let (shared, first, _) = join(&tools, "sam.tail:1", &keys, "w1", "sam", || 7)
        .await
        .unwrap();
    settle().await;
    assert_eq!(
        shared.copy().unwrap().push.pads,
        vec![json!({"name": "one"})]
    );
    let (_, again, _) = join(&tools, "sam.tail:1", &keys, "w1", "sam", || 7)
        .await
        .unwrap();
    assert_eq!(first, again);

    let key = keys.join("w1.tailcat-client");
    settle().await;
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(log.matches("genkey").count(), 1);
    assert_eq!(
        log.matches(&format!("--key {} sam.tail:1", key.display()))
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
    let (method, params, id, _) = request(&mut owner).await;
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
    let (method, params, id, _) = request(&mut owner).await;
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

fn sh34_tools(dir: &Path, gh: &str, tailcat: &str) -> Tools {
    Tools {
        tailcat: fake(dir, "tailcat", tailcat),
        ssh_keygen: fake(dir, "ssh-keygen", "cat >/dev/null; echo SIGNATURE"),
        ssh_add: fake(dir, "ssh-add", "echo 'ssh-ed25519 AAAAkey me@mac'"),
        gh: fake(dir, "gh", gh),
        step: std::time::Duration::from_millis(300),
        dial: std::time::Duration::from_millis(600),
    }
}

const SH34_GH: &str = r#"if [ "$2" = user ]; then echo alex; else echo 'ssh-ed25519 AAAAkey'; fi"#;

async fn sh34_settled(opened: &Opened, dir: &Path, link: &str, ended: bool) -> OpenKnock {
    let mut ticks = tokio::time::interval(std::time::Duration::from_millis(50));
    let mut knock = opened.open(dir, link).unwrap();
    for _ in 0..60 {
        ticks.tick().await;
        knock = opened.open(dir, link).unwrap();
        if knock.state != OpenState::Proving || (!ended && knock.key.is_some()) {
            break;
        }
    }
    knock
}

#[tokio::test]
async fn sh34_a_hung_identity_step_fails_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(dir.path(), "exec sleep 30", "sleep 30");
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert_eq!(knock.state, OpenState::Failed);
    assert_eq!(knock.key, None);
    let cause = knock.cause.unwrap();
    assert!(cause.contains("the gh login"), "{cause}");
    assert!(cause.contains("seconds"), "{cause}");
}

#[tokio::test]
async fn sh34_an_unanswered_dial_fails_naming_the_owner() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        r#"if [ "$1" = genkey ]; then [ "$3" = --key ] || { echo "genkey: parse args: \"$3\": unknown flag" >&2; exit 1; }; touch "$4"; echo nodekey; exit 0; fi
exec sleep 30"#,
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert_eq!(knock.state, OpenState::Failed);
    assert!(knock.cause.unwrap().contains("owner's Mac is unreachable"));
}

#[tokio::test]
async fn sh36_a_refused_genkey_fails_with_the_last_stderr_line() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        "if [ \"$1\" = genkey ]; then echo noise >&2; echo \"genkey: boom\" >&2; exit 1; fi",
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert_eq!(knock.state, OpenState::Failed);
    assert!(
        knock
            .cause
            .unwrap()
            .contains("tailcat genkey failed: genkey: boom")
    );
}

#[tokio::test]
async fn sh34_a_found_key_is_set_before_the_dial() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        r#"if [ "$1" = genkey ]; then [ "$3" = --key ] || { echo "genkey: parse args: \"$3\": unknown flag" >&2; exit 1; }; touch "$4"; echo nodekey; exit 0; fi
exec sleep 30"#,
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", false).await;
    assert_eq!(knock.state, OpenState::Proving);
    assert_eq!(knock.key.as_deref(), Some("AAAAkey"));
}

#[tokio::test]
async fn sh18_the_board_edits_join_the_allowlist() {
    let opened = Opened::default();
    let presence = opened
        .edit("no-such-link", "board.presence", json!({}))
        .await
        .unwrap_err();
    assert_eq!(presence.code, rpc::code::METHOD_NOT_FOUND);
    let spawn = opened
        .edit("no-such-link", "agent.spawn", json!({}))
        .await
        .unwrap_err();
    assert_eq!(spawn.code, rpc::code::METHOD_NOT_FOUND);
    for method in ["board.read", "board.edit", "pad.read"] {
        let unknown = opened
            .edit("no-such-link", method, json!({}))
            .await
            .unwrap_err();
        assert_eq!(unknown.code, rpc::code::NOT_FOUND, "{method}");
    }
}

#[tokio::test]
async fn sh36_a_dial_the_child_refuses_keeps_its_last_stderr_line() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        r#"if [ "$1" = genkey ]; then touch "$4"; echo nodekey; exit 0; fi
[ "$1" = --key ] || { echo "tailcat: parse args: \"$1\": unknown flag" >&2; exit 1; }
echo "tailcat: no route" >&2
exit 1"#,
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert_eq!(knock.state, OpenState::Failed);
    let cause = knock.cause.unwrap();
    assert!(cause.contains("tailcat: no route"), "{cause}");
}

#[tokio::test]
async fn sh36_a_missing_tailcat_names_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let mut tools = sh34_tools(dir.path(), SH34_GH, "exit 0");
    tools.tailcat = dir.path().join("no-such-tailcat");
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert!(knock.cause.unwrap().contains("no-such-tailcat"));
}

#[tokio::test]
async fn sh41_an_instant_exit_keeps_its_last_stderr_line() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        r#"if [ "$1" = genkey ]; then touch "$4"; echo nodekey; exit 0; fi
echo "tailcat: no route" >&2
exit 1"#,
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    assert_eq!(knock.state, OpenState::Failed);
    let cause = knock.cause.unwrap();
    assert!(cause.ends_with("tailcat: no route"), "{cause}");
}

#[tokio::test]
async fn sh41_a_silent_child_adds_nothing_to_the_cause() {
    let dir = tempfile::tempdir().unwrap();
    let tools = sh34_tools(
        dir.path(),
        SH34_GH,
        r#"if [ "$1" = genkey ]; then touch "$4"; echo nodekey; exit 0; fi
exit 1"#,
    );
    let opened = Opened::new(tools, || 7);
    let knock = sh34_settled(&opened, dir.path(), "sam.tail:1/abc", true).await;
    let cause = knock.cause.unwrap();
    assert!(!cause.ends_with(": "), "{cause}");
    assert!(!cause.contains("tailcat"), "{cause}");
}
