#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use contracts::message::{Message, MessageKind, MessageStatus};
use contracts::pad::Pad;
use contracts::todo::{Comment, Todo};
use contracts::{Actor, ActorKind};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) {
    let text = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&text).unwrap(), value);
}

#[test]
fn sh3_guest_actor_round_trips_in_every_record() {
    let guest = Actor {
        kind: ActorKind::Guest,
        id: "octocat".into(),
        parent: Some("a1".into()),
    };
    assert_eq!(
        serde_json::to_value(&guest).unwrap(),
        json!({"kind": "guest", "id": "octocat", "parent": "a1"})
    );
    round_trip(&guest);

    let todo: Todo = serde_json::from_value(json!({
        "id": 1, "title": "t", "body": "", "done": false, "blockers": [], "blocked": false,
        "created_at": 0, "updated_at": 0, "creator": guest, "home": "w1", "owner": guest,
        "refs": [], "priority": null, "pr": null
    }))
    .unwrap();
    assert_eq!(todo.creator, guest);
    assert_eq!(todo.revision, 0);
    round_trip(&todo);

    let pad: Pad = serde_json::from_value(json!({
        "incarnation": "i", "name": "n", "text": "", "updated_at": 0, "revision": 1,
        "home": "w1", "creator": guest, "writtenBy": guest
    }))
    .unwrap();
    assert_eq!(pad.written_by.as_ref(), Some(&guest));
    round_trip(&pad);

    round_trip(&Comment {
        id: 1,
        author: guest.clone(),
        body: "b".into(),
        created_at: 0,
        read: false,
        question: None,
    });
    round_trip(&Message {
        id: 1,
        from: guest,
        to: "door".into(),
        kind: MessageKind::Question,
        body: "b".into(),
        reply_to: None,
        status: MessageStatus::Pending,
        reason: None,
        waiting: None,
        resent: false,
        at: 0,
    });
}
