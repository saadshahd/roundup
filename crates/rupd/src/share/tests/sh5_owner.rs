#![allow(clippy::disallowed_methods)]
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

#[tokio::test]
async fn sh28_an_accepted_guest_joins_through_share_join() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_in(dir.path());
    let alex = key(1);
    let (share, _) = share(Ok(listing(&alex)));
    let share = Arc::new(share);
    daemon.set_share(Arc::clone(&share));
    daemon.set_attest_secret("s3");
    let ws = call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = call(&daemon, "share.start", json!({"workstream": ws})).await["address"]
        .as_str()
        .unwrap()
        .to_owned();
    let link = address.rsplit('/').next().unwrap().to_owned();
    let knock = waiting(&share, &alex, &ws, &link);

    let mut peer = owner(false);
    peer.peer_key = Some(GUEST.to_owned());
    let join = json!({"workstream": ws, "login": "alex"});
    let early = daemon.route(&mut peer, "share.join", join.clone()).await;
    assert_eq!(early.unwrap_err().code, rpc::code::FORBIDDEN);
    assert!(peer.guest.is_none());

    let mut app = owner(false);
    daemon
        .route(&mut app, "app.attest", json!({"secret": "s3"}))
        .await
        .unwrap();
    daemon
        .route(&mut app, "share.accept", json!({"knock": knock}))
        .await
        .unwrap();

    let snapshot = daemon.route(&mut peer, "share.join", join).await.unwrap();
    assert_eq!(snapshot["workstream"], ws);
    assert_eq!(snapshot["name"], "Shared");
    assert!(peer.guest.is_some());
}
