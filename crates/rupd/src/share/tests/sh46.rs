#![allow(clippy::disallowed_methods)]
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncWriteExt, duplex};

use crate::auto_tests::call;
use crate::bridge::Link;
use crate::connection::Frame;
use crate::share::guest::Shared;
use crate::share::{GithubKeys, Share};
use crate::tests::daemon_in;
use crate::{Actor, Conn, Daemon};

const NODE: &str = "nodekey:alex-laptop";

struct Named(Result<String, String>);

impl GithubKeys for Named {
    fn keys(&self, _login: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn login(&self) -> Result<String, String> {
        self.0.clone()
    }
}

async fn pushed(login: Result<String, String>) -> (Value, Arc<Daemon>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    daemon.me.get_or_init(|| Arc::downgrade(&daemon));
    daemon.set_share(Arc::new(Share::new(
        "owner".into(),
        Arc::new(|| 1_000),
        Arc::new(Named(login)),
    )));
    let ws = call(&daemon, "rail.createWorkstream", json!({"name": "Shared"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(&daemon, "share.start", json!({"workstream": ws})).await;
    daemon.admit_guest(&ws, "alex", NODE);
    let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut conn = Conn {
        actor: Actor::user(),
        attested: false,
        settings_granted: false,
        guest: None,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    daemon
        .bind_guest(&mut conn, &ws, "alex", NODE, None)
        .unwrap();
    daemon.push_to_guest(&conn);
    let frame = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if let Some(Frame::Value(value)) = rx.recv().await
                && value["method"] == "share.push"
            {
                return value;
            }
        }
    })
    .await
    .expect("a push");
    (frame, daemon, dir)
}

#[tokio::test]
async fn sh46_a_push_names_the_owner_login() {
    let (frame, _daemon, _dir) = pushed(Ok("sam".into())).await;
    assert_eq!(frame["params"]["snapshot"]["owner"], "sam");
}

#[tokio::test]
async fn sh46_an_unnamed_owner_still_shares() {
    let (frame, _daemon, _dir) = pushed(Err("not logged in".into())).await;
    assert_eq!(frame["params"]["snapshot"]["owner"], "");
}

#[tokio::test]
async fn sh46_an_unreachable_cause_names_the_owner() {
    let (frame, _daemon, _dir) = pushed(Ok("sam".into())).await;
    let (guest_read, mut to_guest) = duplex(1 << 16);
    let (guest_write, _owner_read) = duplex(1 << 16);
    let shared = Shared::serve(
        Link {
            read: Box::new(guest_read),
            write: Box::new(guest_write),
            hold: Box::new(()),
        },
        "",
        || 5,
    );
    to_guest
        .write_all(format!("{frame}\n").as_bytes())
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    drop(to_guest);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let err = shared
        .call("pad.write", json!({"name": "one"}))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "sam's Mac is unreachable (asleep or offline)"
    );
}
