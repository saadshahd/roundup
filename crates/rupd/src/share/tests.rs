use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use contracts::share::{KnockState, ProveParams};

use super::sshsig::{self, Ed25519Key};
use super::*;

const OWNER: &str = "nodekey:owner";
const GUEST: &str = "nodekey:alex";
const WS: &str = "ws-1";

struct Listed(Result<Vec<String>, String>);

impl GithubKeys for Listed {
    fn keys(&self, _login: &str) -> Result<Vec<String>, String> {
        self.0.clone()
    }
}

struct Signer {
    seed: [u8; 32],
    public: Ed25519Key,
}

fn key(seed: u8) -> Signer {
    let seed = [seed; 32];
    let (public, _) = sshsig::sign(&seed, NAMESPACE, b"");
    Signer { seed, public }
}

fn listing(key: &Signer) -> Vec<String> {
    vec![key.public.to_openssh()]
}

fn share(github: Result<Vec<String>, String>) -> (Share, Arc<AtomicI64>) {
    let now = Arc::new(AtomicI64::new(1_000));
    let clock = Arc::clone(&now);
    let share = Share::new(
        OWNER.into(),
        Arc::new(move || clock.load(Ordering::SeqCst)),
        Arc::new(Listed(github)),
    );
    (share, now)
}

fn link_id(share: &Share) -> String {
    share
        .start(WS)
        .unwrap()
        .address
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn sign(key: &Signer, message: &[u8]) -> String {
    sshsig::sign(&key.seed, NAMESPACE, message).1
}

fn prove_with(share: &Share, signer: &Signer, knock: &str, link: &str, nonce: &str) -> ProveParams {
    let message = share.signed_message(WS, link, GUEST, "alex", nonce);
    ProveParams {
        knock: knock.into(),
        login: "alex".into(),
        signature: sign(signer, &message),
    }
}

fn knocked(share: &Share) -> (String, String, String) {
    let link = link_id(share);
    let challenge = share.knock(&link, GUEST, GUEST).unwrap();
    (link, challenge.knock, challenge.nonce)
}

#[test]
fn sh5_a_dead_link_takes_no_knock() {
    let (share, now) = share(Ok(vec![]));
    let link = link_id(&share);
    let challenge = share.knock(&link, GUEST, GUEST).unwrap();
    assert_eq!(challenge.nonce.len(), 64);
    assert_eq!(share.knocks(WS).len(), 1);

    now.store(1_000 + LINK_DAYS_MS - 1, Ordering::SeqCst);
    share.knock(&link, GUEST, GUEST).unwrap();

    now.store(1_000 + LINK_DAYS_MS, Ordering::SeqCst);
    assert_eq!(
        share.knock(&link, GUEST, GUEST),
        Err(ShareError::LinkClosed)
    );

    now.store(1_000, Ordering::SeqCst);
    share.revoke(WS);
    assert_eq!(
        share.knock(&link, GUEST, GUEST),
        Err(ShareError::LinkClosed)
    );
    assert_eq!(share.knocks(WS).len(), 2);

    let fresh = link_id(&share);
    assert_ne!(fresh, link);
    share.stop(WS);
    assert_eq!(
        share.knock(&fresh, GUEST, GUEST),
        Err(ShareError::LinkClosed)
    );
}

#[test]
fn sh5_the_queue_holds_twenty_knocks() {
    let (share, _) = share(Ok(vec![]));
    let link = link_id(&share);
    for _ in 0..QUEUE_MAX {
        share.knock(&link, GUEST, GUEST).unwrap();
    }
    assert_eq!(share.knock(&link, GUEST, GUEST), Err(ShareError::QueueFull));
    assert_eq!(share.knocks(WS).len(), QUEUE_MAX);
}

#[test]
fn sh5_accept_refuses_a_knock_of_a_dead_link() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    share
        .prove(GUEST, &prove_with(&share, &alex, &knock, &link, &nonce))
        .unwrap();
    share.revoke(WS);
    let attested = Attestation(());
    assert_eq!(share.accept(&attested, &knock), Err(ShareError::LinkClosed));
    assert!(share.guests(WS).is_empty());
}

#[test]
fn sh6_an_unlisted_key_is_refused() {
    let (alex, other) = (key(1), key(2));
    let (share, _) = share(Ok(listing(&other)));
    let (link, knock, nonce) = knocked(&share);
    let err = share
        .prove(GUEST, &prove_with(&share, &alex, &knock, &link, &nonce))
        .unwrap_err();
    let fingerprint = alex.public.fingerprint();
    assert_eq!(
        err,
        ShareError::KeyNotListed {
            login: "alex".into(),
            key: fingerprint
        }
    );
    assert_eq!(
        share.knocks(WS).first().map(|k| k.state),
        Some(KnockState::Proving)
    );
}

#[test]
fn sh6_a_listed_key_proves_the_login() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    let proven = share
        .prove(GUEST, &prove_with(&share, &alex, &knock, &link, &nonce))
        .unwrap();
    assert_eq!(proven.login.as_deref(), Some("alex"));
    assert_eq!(proven.state, KnockState::Waiting);
}

#[test]
fn sh6_an_unreachable_github_refuses() {
    let alex = key(1);
    let (share, _) = share(Err("no network".into()));
    let (link, knock, nonce) = knocked(&share);
    let err = share
        .prove(GUEST, &prove_with(&share, &alex, &knock, &link, &nonce))
        .unwrap_err();
    assert_eq!(err, ShareError::GithubUnreachable("no network".into()));
    assert_eq!(
        share.knocks(WS).first().map(|k| k.state),
        Some(KnockState::Proving)
    );
}

#[test]
fn sh7_a_nonce_proves_once() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    let params = prove_with(&share, &alex, &knock, &link, &nonce);
    share.prove(GUEST, &params).unwrap();
    assert_eq!(share.prove(GUEST, &params), Err(ShareError::NotProving));
}

#[test]
fn sh7_a_nonce_expires_after_five_minutes() {
    let alex = key(1);
    let (share, now) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    let params = prove_with(&share, &alex, &knock, &link, &nonce);
    now.store(1_000 + NONCE_MS, Ordering::SeqCst);
    assert_eq!(share.prove(GUEST, &params), Err(ShareError::NonceExpired));
    now.store(1_000 + NONCE_MS - 1, Ordering::SeqCst);
    share.prove(GUEST, &params).unwrap();
}

#[test]
fn sh7_a_nonce_serves_only_its_own_knock() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, first, first_nonce) = knocked(&share);
    let second = share.knock(&link, GUEST, GUEST).unwrap();
    let params = prove_with(&share, &alex, &second.knock, &link, &first_nonce);
    assert_eq!(share.prove(GUEST, &params), Err(ShareError::BadSignature));
    share
        .prove(
            GUEST,
            &prove_with(&share, &alex, &first, &link, &first_nonce),
        )
        .unwrap();
}

#[test]
fn sh8_a_signature_naming_another_nodekey_is_refused() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    let params = prove_with(&share, &alex, &knock, &link, &nonce);
    assert_eq!(
        share.prove("nodekey:attacker", &params),
        Err(ShareError::OtherNodekey)
    );
    assert_eq!(
        share.knock(&link, "nodekey:attacker", GUEST),
        Err(ShareError::OtherNodekey)
    );
    let message = share.signed_message(WS, &link, "nodekey:attacker", "alex", &nonce);
    let named_other = ProveParams {
        signature: sign(&alex, &message),
        ..params
    };
    assert_eq!(
        share.prove(GUEST, &named_other),
        Err(ShareError::BadSignature)
    );
}

#[test]
fn sh8_a_signature_over_another_field_is_refused() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    let other_ws = share.signed_message("ws-2", &link, GUEST, "alex", &nonce);
    let other_link = share.signed_message(WS, "00", GUEST, "alex", &nonce);
    let other_login = share.signed_message(WS, &link, GUEST, "bob", &nonce);
    let other_nonce = share.signed_message(WS, &link, GUEST, "alex", "00");
    let wrong_owner = { elsewhere().signed_message(WS, &link, GUEST, "alex", &nonce) };
    for message in [other_ws, other_link, other_login, other_nonce, wrong_owner] {
        let params = ProveParams {
            knock: knock.clone(),
            login: "alex".into(),
            signature: sign(&alex, &message),
        };
        assert_eq!(share.prove(GUEST, &params), Err(ShareError::BadSignature));
    }
    assert_eq!(
        share.knocks(WS).first().map(|k| k.state),
        Some(KnockState::Proving)
    );
}

fn elsewhere() -> Share {
    Share::new(
        "nodekey:other-owner".into(),
        Arc::new(|| 0),
        Arc::new(Listed(Ok(vec![]))),
    )
}

#[test]
fn sh9_both_sides_compute_the_same_words() {
    let alex = key(1);
    let (owner, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&owner);
    let proven = owner
        .prove(GUEST, &prove_with(&owner, &alex, &knock, &link, &nonce))
        .unwrap();
    let (guest_side, _) = share(Ok(vec![]));
    let message = guest_side.signed_message(WS, &link, GUEST, "alex", &nonce);
    let words = words::of(&message);
    assert_eq!(proven.words, Some(words.clone()));
    assert_eq!(words.len(), 4);
    let list = bip39::Language::English.word_list();
    assert!(words.iter().all(|w| list.contains(&w.as_str())));
    assert_eq!(
        owner.knocks(WS).first().and_then(|k| k.words.clone()),
        Some(words)
    );
}

#[test]
fn sh9_a_differing_field_changes_the_words() {
    let (share, _) = share(Ok(vec![]));
    let base = words::of(&share.signed_message(WS, "aa", GUEST, "alex", "n1"));
    for message in [
        share.signed_message("ws-2", "aa", GUEST, "alex", "n1"),
        share.signed_message(WS, "ab", GUEST, "alex", "n1"),
        share.signed_message(WS, "aa", "nodekey:bob", "alex", "n1"),
        share.signed_message(WS, "aa", GUEST, "bob", "n1"),
        share.signed_message(WS, "aa", GUEST, "alex", "n2"),
        elsewhere().signed_message(WS, "aa", GUEST, "alex", "n1"),
    ] {
        assert_ne!(words::of(&message), base);
    }
}

#[test]
fn sh9_share_accept_is_attested() {
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let (link, knock, nonce) = knocked(&share);
    assert_eq!(
        share.accept(&Attestation(()), &knock),
        Err(ShareError::NotProven)
    );
    share
        .prove(GUEST, &prove_with(&share, &alex, &knock, &link, &nonce))
        .unwrap();
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: crate::Actor::user(),
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    assert!(matches!(
        Attestation::of(&conn),
        Err(ShareError::NotAttested)
    ));
    conn.attested = true;
    let attested = Attestation::of(&conn).unwrap();
    let guest = share.accept(&attested, &knock).unwrap();
    assert_eq!(guest.login, "alex");
    assert_eq!(guest.nodekey, GUEST);
    assert_eq!(share.guests(WS), vec![guest]);
}

mod sh12 {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

    use parking_lot::Mutex;

    use super::super::tailcat::{self, Child, Cli, Tailcat, TailcatError};

    #[derive(Default)]
    struct Log {
        keys: Mutex<Vec<String>>,
        serves: Mutex<Vec<String>>,
        killed: Mutex<Vec<String>>,
        dead: Mutex<Vec<Arc<AtomicBool>>>,
        version: Mutex<String>,
        refuse: Mutex<bool>,
    }

    struct Fake(Arc<Log>);

    struct Kid(Arc<Log>, String, Arc<AtomicBool>);

    impl Child for Kid {
        fn address(&self) -> &str {
            "tailcat:full-address"
        }
        fn exited(&mut self) -> bool {
            self.2.load(Ordering::SeqCst)
        }
        fn kill(&mut self) {
            self.0.killed.lock().push(self.1.clone());
        }
    }

    impl Cli for Fake {
        fn version(&self) -> Result<String, String> {
            Ok(self.0.version.lock().clone())
        }
        fn genkey(&self, key: &str, _relay: &str) -> Result<(), String> {
            self.0.keys.lock().push(key.to_owned());
            Ok(())
        }
        fn delete_key(&self, key: &str) -> Result<(), String> {
            self.0.keys.lock().retain(|k| k != key);
            Ok(())
        }
        fn serve(&self, key: &str) -> Result<Box<dyn Child>, String> {
            if *self.0.refuse.lock() {
                return Err("no relay".to_owned());
            }
            self.0.serves.lock().push(key.to_owned());
            let dead = Arc::new(AtomicBool::new(false));
            self.0.dead.lock().push(Arc::clone(&dead));
            Ok(Box::new(Kid(Arc::clone(&self.0), key.to_owned(), dead)))
        }
    }

    fn tailcat() -> (Tailcat, Arc<Log>, Arc<AtomicI64>) {
        let log = Arc::new(Log::default());
        *log.version.lock() = "tailcat v0.8.0".into();
        let now = Arc::new(AtomicI64::new(0));
        let clock = Arc::clone(&now);
        let t = Tailcat::new(
            Arc::new(Fake(Arc::clone(&log))),
            Arc::new(move || clock.load(Ordering::SeqCst)),
        );
        (t, log, now)
    }

    #[test]
    fn sh12_a_wrong_tailcat_version_is_refused() {
        let (t, log, _) = tailcat();
        let cli = Fake(Arc::clone(&log));
        assert_eq!(tailcat::check(&cli), Ok(()));
        *log.version.lock() = "tailcat v0.9.1".into();
        assert_eq!(
            tailcat::check(&cli),
            Err(TailcatError::Version {
                found: "v0.9.1".into()
            })
        );
        assert!(t.start("ws-1", "").is_err());
        assert!(log.serves.lock().is_empty());
    }

    #[test]
    fn sh12_one_child_serves_a_shared_workstream() {
        let (t, log, _) = tailcat();
        assert!(t.serving().is_empty());
        let first = t.start("ws-1", "").unwrap();
        assert_eq!(t.start("ws-1", "").unwrap(), first);
        assert_eq!(log.serves.lock().len(), 1);
        assert_eq!(t.serving(), vec!["ws-1".to_owned()]);
        let args = tailcat::serve_args("roundup-ws-1", std::path::Path::new("/app/rup"));
        assert!(args.contains(&"--full-address".to_owned()));
        assert_eq!(args[args.len() - 3..], ["--", "/app/rup", "share-pipe"]);
        assert_eq!(tailcat::genkey_args("k", "")[2], "--region=auto");
        assert_eq!(
            tailcat::genkey_args("k", "https://derp.example.com:443/")[2],
            "--region=derp.example.com"
        );
    }

    #[test]
    fn sh12_an_exited_child_restarts_with_backoff() {
        let (t, log, now) = tailcat();
        t.start("ws-1", "").unwrap();
        t.supervise();
        assert_eq!(log.serves.lock().len(), 1);
        log.dead.lock()[0].store(true, Ordering::SeqCst);
        t.supervise();
        assert_eq!(log.serves.lock().len(), 1, "waits out the first backoff");
        now.store(1_000, Ordering::SeqCst);
        t.supervise();
        log.dead.lock()[1].store(true, Ordering::SeqCst);
        now.store(1_500, Ordering::SeqCst);
        t.supervise();
        now.store(2_500, Ordering::SeqCst);
        t.supervise();
        assert_eq!(log.serves.lock().len(), 2, "the second wait is longer");
        now.store(3_500, Ordering::SeqCst);
        t.supervise();
        assert_eq!(log.serves.lock().len(), 3);
    }

    fn restarted(
        store: &Path,
        log: &Arc<Log>,
        now: &Arc<AtomicI64>,
    ) -> (super::super::Share, Arc<Tailcat>) {
        let clock = Arc::clone(now);
        let t = Arc::new(Tailcat::new(
            Arc::new(Fake(Arc::clone(log))),
            Arc::new(|| 0),
        ));
        let share = super::super::Share::new(
            "owner".into(),
            Arc::new(move || clock.load(Ordering::SeqCst)),
            Arc::new(super::super::Gh),
        )
        .with_store(store.to_path_buf())
        .with_tailcat(Arc::clone(&t));
        (share, t)
    }

    fn world() -> (tempfile::TempDir, Arc<Log>, Arc<AtomicI64>) {
        let log = Arc::new(Log::default());
        *log.version.lock() = "tailcat v0.8.0".into();
        (
            tempfile::tempdir().unwrap(),
            log,
            Arc::new(AtomicI64::new(1_000)),
        )
    }

    fn id_of(link: &contracts::share::ShareLink) -> String {
        link.address
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn sh42_a_restart_serves_a_live_share_again() {
        let (dir, log, now) = world();
        let store = dir.path().join("links.json");
        let (before, _) = restarted(&store, &log, &now);
        let given = before.start("ws-1").unwrap();

        let (after, t) = restarted(&store, &log, &now);
        assert!(after.resume().is_empty());
        assert_eq!(t.serving(), vec!["ws-1".to_owned()]);
        assert_eq!(log.keys.lock().len(), 1, "the saved key is not made again");
        assert_eq!(log.serves.lock().len(), 2);
        assert_eq!(after.start("ws-1").unwrap(), given);
        assert!(after.knock(&id_of(&given), "nk", "nk").is_ok());
    }

    #[test]
    fn sh42_a_restart_does_not_serve_a_revoked_or_expired_link() {
        let (dir, log, now) = world();
        let store = dir.path().join("links.json");
        let (before, _) = restarted(&store, &log, &now);
        before.start("revoked").unwrap();
        before.start("expired").unwrap();
        before.revoke("revoked");

        now.store(1_000 + super::super::LINK_DAYS_MS, Ordering::SeqCst);
        let (after, t) = restarted(&store, &log, &now);
        assert!(after.resume().is_empty());
        assert!(t.serving().is_empty());
        assert_eq!(log.serves.lock().len(), 2, "only the first run served");
    }

    #[test]
    fn sh42_a_guest_opening_a_closed_link_is_told_it_is_closed() {
        let (dir, log, now) = world();
        let store = dir.path().join("links.json");
        let (before, _) = restarted(&store, &log, &now);
        let revoked = id_of(&before.start("ws-1").unwrap());
        before.revoke("ws-1");

        let (after, _) = restarted(&store, &log, &now);
        let err = after.knock(&revoked, "nk", "nk").unwrap_err();
        assert_eq!(err, super::super::ShareError::LinkClosed);
        assert_eq!(err.to_string(), "the Share link is closed");
    }

    #[test]
    fn sh42_a_failed_restart_serve_is_not_answered_as_served() {
        let (dir, log, now) = world();
        let store = dir.path().join("links.json");
        let (before, _) = restarted(&store, &log, &now);
        let given = before.start("ws-1").unwrap();

        let (after, t) = restarted(&store, &log, &now);
        *log.refuse.lock() = true;
        let failed = after.resume();
        assert_eq!(failed.len(), 1);
        assert!(failed[0].1.to_string().contains("no relay"));
        assert!(t.serving().is_empty());
        assert_eq!(log.keys.lock().len(), 1, "the key survives the failure");
        assert!(after.start("ws-1").is_err());

        *log.refuse.lock() = false;
        assert_eq!(after.start("ws-1").unwrap(), given);
        assert_eq!(t.serving(), vec!["ws-1".to_owned()]);
    }

    #[test]
    fn sh12_stop_kills_the_child_and_deletes_the_key() {
        let (t, log, _) = tailcat();
        t.start("ws-1", "").unwrap();
        t.start("ws-2", "").unwrap();
        t.stop("ws-1");
        assert_eq!(*log.killed.lock(), vec!["roundup-ws-1".to_owned()]);
        assert_eq!(*log.keys.lock(), vec!["roundup-ws-2".to_owned()]);
        assert_eq!(t.serving(), vec!["ws-2".to_owned()]);
    }

    #[test]
    fn sh12_share_start_and_stop_drive_the_child() {
        let (t, log, _) = tailcat();
        let t = Arc::new(t);
        let share = super::super::Share::new(
            "owner".into(),
            Arc::new(|| 1_000),
            Arc::new(super::super::Gh),
        )
        .with_tailcat(Arc::clone(&t));
        let link = share.start("ws-1").unwrap();
        assert!(link.address.starts_with("tailcat:full-address/"));
        assert_eq!(t.serving(), vec!["ws-1".to_owned()]);
        share.stop("ws-1");
        assert!(t.serving().is_empty());
        assert!(log.keys.lock().is_empty());
        *log.version.lock() = "tailcat v0.9.1".into();
        assert!(share.start("ws-2").is_err());
    }

    #[tokio::test]
    async fn sh12_rpc_dispatches_share_start_and_stop_to_the_supervised_child() {
        use crate::auto_tests::call;
        use serde_json::{Value, json};
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::tests::daemon_in(dir.path());
        let (t, _, _) = tailcat();
        let t = Arc::new(t);
        daemon.set_share(Arc::new(
            super::super::Share::new(
                String::new(),
                Arc::new(|| 1_000),
                Arc::new(super::super::Gh),
            )
            .with_tailcat(Arc::clone(&t)),
        ));
        let shared = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        call(
            &daemon,
            "share.setRelay",
            json!({"relay":" https://relay.test "}),
        )
        .await;
        assert_eq!(
            call(&daemon, "share.relay", Value::Null).await,
            json!({"relay":"https://relay.test"})
        );
        let link = call(&daemon, "share.start", json!({"workstream": shared})).await;
        assert!(link["address"].as_str().unwrap().starts_with("tailcat:"));
        assert_eq!(t.serving(), vec![shared.clone()]);
        call(&daemon, "share.stop", json!({"workstream": shared})).await;
        assert!(t.serving().is_empty());
    }

    fn sources(dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "phone" && name != "tests" {
                    sources(&path, out);
                }
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let live = text.split("#[cfg(test)]").next().unwrap_or("");
                if live.contains("TcpListener") || live.contains("UdpSocket") {
                    out.push(path.display().to_string());
                }
            }
        }
    }

    #[test]
    fn sh12_rupd_opens_no_other_listener() {
        let mut found = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert_eq!(found, Vec::<String>::new());
    }
}

fn broken_random(_: &mut [u8]) -> Result<(), getrandom::Error> {
    Err(getrandom::Error::UNSUPPORTED)
}

#[test]
fn sh20_a_failed_random_source_fails_share_start() {
    let (mut share, _) = share(Ok(vec![]));
    share.random = broken_random;
    assert_eq!(share.start(WS), Err(ShareError::RandomSource));
    assert!(share.state.lock().links.is_empty());
}

#[test]
fn sh20_a_failed_random_source_fails_share_knock() {
    let (mut share, _) = share(Ok(vec![]));
    let link = link_id(&share);
    share.random = broken_random;
    assert_eq!(
        share.knock(&link, GUEST, GUEST),
        Err(ShareError::RandomSource)
    );
    assert!(share.knocks(WS).is_empty());
}

mod sh5_owner {
    use super::*;
    use crate::auto_tests::call;
    use crate::tests::daemon_in;
    use serde_json::json;

    fn owner(attested: bool) -> Conn {
        let (events, _) = tokio::sync::mpsc::unbounded_channel();
        Conn {
            attested,
            settings_granted: false,
            guest: None,
            actor: crate::Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        }
    }

    async fn door_status(daemon: &crate::Daemon, id: &str) -> (String, String) {
        let tree = call(daemon, "rail.tree", serde_json::Value::Null).await;
        let row = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap();
        (
            row["status"]["kind"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            row["status"]["label"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        )
    }

    fn waiting(share: &Share, signer: &Signer, ws: &str, link: &str) -> String {
        let challenge = share.knock(link, GUEST, GUEST).unwrap();
        let message = share.signed_message(ws, link, GUEST, "alex", &challenge.nonce);
        let params = ProveParams {
            knock: challenge.knock.clone(),
            login: "alex".into(),
            signature: sign(signer, &message),
        };
        share.prove(GUEST, &params).unwrap();
        challenge.knock
    }

    #[tokio::test]
    async fn sh23_a_guests_knock_and_prove_reach_share_with_the_peer_key() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon_in(dir.path());
        let alex = key(1);
        let (share, _) = share(Ok(listing(&alex)));
        let share = Arc::new(share);
        daemon.set_share(Arc::clone(&share));
        let ws = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let address = call(&daemon, "share.start", json!({"workstream": ws})).await["address"]
            .as_str()
            .unwrap()
            .to_owned();
        let link = address.rsplit('/').next().unwrap().to_owned();

        let mut local = owner(false);
        let refused = daemon
            .route(
                &mut local,
                "share.knock",
                json!({"link": link, "nodekey": GUEST}),
            )
            .await;
        assert_eq!(refused.unwrap_err().code, rpc::code::INVALID_PARAMS);
        assert!(share.knocks(&ws).is_empty());

        let mut peer = owner(false);
        peer.peer_key = Some(GUEST.to_owned());
        let other = daemon
            .route(
                &mut peer,
                "share.knock",
                json!({"link": link, "nodekey": "nodekey:other"}),
            )
            .await;
        assert_eq!(other.unwrap_err().code, rpc::code::INVALID_PARAMS);
        assert!(share.knocks(&ws).is_empty());
        let off = daemon
            .dispatch(
                &mut peer,
                r#"{"jsonrpc":"2.0","id":1,"method":"rail.tree"}"#,
                None,
            )
            .await;
        let Some(crate::Frame::Value(off)) = off else {
            panic!("no answer");
        };
        assert_eq!(off["error"]["code"], rpc::code::METHOD_NOT_FOUND);

        let challenge = daemon
            .route(
                &mut peer,
                "share.knock",
                json!({"link": link, "nodekey": GUEST}),
            )
            .await
            .unwrap();
        let nonce = challenge["nonce"].as_str().unwrap();
        let message = share.signed_message(&ws, &link, GUEST, "alex", nonce);
        let proved = daemon
            .route(
                &mut peer,
                "share.prove",
                json!({"knock": challenge["knock"], "login": "alex", "signature": sign(&alex, &message)}),
            )
            .await
            .unwrap();
        assert_eq!(proved["state"], "waiting");
        assert_eq!(share.knocks(&ws)[0].login.as_deref(), Some("alex"));
    }

    #[tokio::test]
    async fn sh23_a_proven_login_turns_the_door_needs_you() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon_in(dir.path());
        let alex = key(1);
        let (share, _) = share(Ok(listing(&alex)));
        let share = Arc::new(share);
        daemon.set_share(Arc::clone(&share));
        let ws = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let address = call(&daemon, "share.start", json!({"workstream": ws})).await["address"]
            .as_str()
            .unwrap()
            .to_owned();
        let link = address.rsplit('/').next().unwrap().to_owned();
        let mut peer = owner(false);
        peer.peer_key = Some(GUEST.to_owned());
        let challenge = daemon
            .route(
                &mut peer,
                "share.knock",
                json!({"link": link, "nodekey": GUEST}),
            )
            .await
            .unwrap();
        let nonce = challenge["nonce"].as_str().unwrap();
        let message = share.signed_message(&ws, &link, GUEST, "alex", nonce);
        let proved = daemon
            .route(
                &mut peer,
                "share.prove",
                json!({"knock": challenge["knock"], "login": "alex", "signature": sign(&alex, &message)}),
            )
            .await;
        proved.unwrap();
        assert_eq!(
            door_status(&daemon, &ws).await,
            ("needs-you".to_owned(), "@alex knocks".to_owned())
        );
    }

    #[tokio::test]
    async fn sh23_a_refused_prove_leaves_the_door() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon_in(dir.path());
        let alex = key(1);
        let (share, _) = share(Ok(listing(&alex)));
        let share = Arc::new(share);
        daemon.set_share(Arc::clone(&share));
        let ws = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let before = door_status(&daemon, &ws).await;
        let address = call(&daemon, "share.start", json!({"workstream": ws})).await["address"]
            .as_str()
            .unwrap()
            .to_owned();
        let link = address.rsplit('/').next().unwrap().to_owned();
        let mut peer = owner(false);
        peer.peer_key = Some(GUEST.to_owned());
        let challenge = daemon
            .route(
                &mut peer,
                "share.knock",
                json!({"link": link, "nodekey": GUEST}),
            )
            .await
            .unwrap();
        let nonce = challenge["nonce"].as_str().unwrap();
        let message = share.signed_message(&ws, &link, GUEST, "alex", nonce);
        let proved = daemon
            .route(
                &mut peer,
                "share.prove",
                json!({"knock": challenge["knock"], "login": "alex", "signature": sign(&key(2), &message)}),
            )
            .await;
        assert!(proved.is_err());
        assert_eq!(door_status(&daemon, &ws).await, before);
    }

    #[tokio::test]
    async fn sh5_the_owner_rpc_decides_knocks_and_the_door_asks() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon_in(dir.path());
        daemon.set_attest_secret("s3");
        let alex = key(1);
        let (share, _) = share(Ok(listing(&alex)));
        let share = Arc::new(share);
        daemon.set_share(Arc::clone(&share));
        let ws = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let before = door_status(&daemon, &ws).await;
        let link = call(&daemon, "share.start", json!({"workstream": ws})).await;
        let link = link["address"]
            .as_str()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap()
            .to_owned();
        let first = waiting(&share, &alex, &ws, &link);
        let knocks = call(&daemon, "share.knocks", json!({"workstream": ws})).await;
        assert_eq!(knocks["knocks"][0]["state"], "waiting");

        let mut plain = owner(false);
        for (method, params) in [
            ("share.accept", json!({"knock": first})),
            ("share.deny", json!({"knock": first})),
            ("share.remove", json!({"workstream": ws, "login": "alex"})),
        ] {
            let refused = daemon.route(&mut plain, method, params).await;
            assert_eq!(refused.unwrap_err().code, rpc::code::FORBIDDEN, "{method}");
        }

        daemon.tell_knocks(&share);
        assert_eq!(
            door_status(&daemon, &ws).await,
            ("needs-you".to_owned(), "@alex knocks".to_owned())
        );

        let mut app = owner(false);
        daemon
            .route(&mut app, "app.attest", json!({"secret": "s3"}))
            .await
            .unwrap();
        daemon
            .route(&mut app, "share.accept", json!({"knock": first}))
            .await
            .unwrap();
        assert_eq!(door_status(&daemon, &ws).await, before);
        let mut guest = owner(false);
        daemon
            .bind_guest(&mut guest, &ws, "alex", GUEST, None)
            .unwrap();

        let second = waiting(&share, &alex, &ws, &link);
        daemon.tell_knocks(&share);
        assert_eq!(door_status(&daemon, &ws).await.1, "@alex knocks");
        daemon
            .route(&mut app, "share.deny", json!({"knock": second}))
            .await
            .unwrap();
        assert_eq!(door_status(&daemon, &ws).await, before);

        let third = waiting(&share, &alex, &ws, &link);
        daemon.tell_knocks(&share);
        call(&daemon, "share.stop", json!({"workstream": ws})).await;
        assert!(share.waiting().is_empty(), "{third}");
        assert_eq!(door_status(&daemon, &ws).await, before);

        daemon
            .route(
                &mut app,
                "share.remove",
                json!({"workstream": ws, "login": "alex"}),
            )
            .await
            .unwrap();
        assert!(
            daemon
                .bind_guest(&mut owner(false), &ws, "alex", GUEST, None)
                .is_err()
        );
    }
}
