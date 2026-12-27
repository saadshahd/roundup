use crate::daemon;
use contracts::EventData;
use rupd::test_support::until;
use serde_json::json;

#[tokio::test]
async fn e6_a_shim_started_at_once_goes_pending_to_up_and_never_missing() {
    use contracts::EventData;
    use contracts::agent::{Channel, RailNode};

    let project = daemon::start_real("e6_immediate_shim", &[]);
    let mut events = project.subscribed().await;

    let node: RailNode = serde_json::from_value(
        tokio::time::timeout(
            project.bound(),
            events.request(
                "agent.spawn",
                json!({
                    "cwd": project.dir.path(), "prompt": "E10 immediate shim"
                }),
            ),
        )
        .await
        .expect("agent.spawn answers within the bound")
        .unwrap(),
    )
    .unwrap();
    assert_eq!(node.channel(), Some(Channel::Pending));

    let started = std::time::Instant::now();
    let mut channels = vec![Channel::Pending];
    loop {
        let channel = project
            .next(&mut events, |data| match data {
                EventData::AgentChannel(event) if event.id == node.id => Some(event.channel),
                _ => None,
            })
            .await;
        eprintln!(
            "E6 channel {channel:?} at {:?} after spawn response",
            started.elapsed()
        );
        channels.push(channel);
        if channel == Channel::Up {
            break;
        }
    }
    assert_eq!(channels, [Channel::Pending, Channel::Up]);
    assert!(
        tokio::time::timeout(agents::CHANNEL_DEADLINE, async {
            loop {
                let channel = project
                    .next(&mut events, |data| match data {
                        EventData::AgentChannel(event) if event.id == node.id => {
                            Some(event.channel)
                        }
                        _ => None,
                    })
                    .await;
                assert_eq!(channel, Channel::Up, "Channel changed after Up");
            }
        })
        .await
        .is_err()
    );
    assert_eq!(
        project
            .rail_tree(&events)
            .await
            .into_iter()
            .find(|entry| entry.id == node.id)
            .unwrap()
            .channel(),
        Some(Channel::Up)
    );
    let model = project.model.as_ref().unwrap();
    until(project.bound(), "model call from real Claude", || {
        model
            .journal()
            .iter()
            .any(|entry| entry["body"]["tools"].is_array())
            .then_some(())
    })
    .await;
    model.assert_matched();
}

#[tokio::test]
async fn e6_no_shim_is_missing_hooks_do_not_count_and_a_late_channel_up_is_up() {
    use contracts::agent::{Channel, RailNode};

    let project = daemon::start(&[("ROUNDUP_CHANNEL_DEADLINE_MS", "500")]);
    let mut events = project.subscribed().await;
    let node: RailNode = serde_json::from_value(
        events
            .request(
                "agent.spawn",
                json!({"cwd": project.dir.path(), "prompt": "E6 no shim"}),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    let id = node.id.clone();
    assert_eq!(node.channel(), Some(Channel::Pending));
    for hook in ["SessionStart", "UserPromptSubmit", "Stop"] {
        daemon::signal(&events, &id, json!({"hook_event_name": hook})).await;
    }
    let status = |tree: Vec<RailNode>| {
        let node = tree.into_iter().find(|n| n.id == id).unwrap();
        (node.channel(), node.status().unwrap().kind)
    };
    let before = status(project.rail_tree(&events).await);
    assert_eq!(before.0, Some(Channel::Pending), "hooks do not count");

    let next_channel = |data| match data {
        EventData::AgentChannel(event) if event.id == id => Some(event.channel),
        _ => None,
    };
    assert_eq!(
        project.next(&mut events, next_channel).await,
        Channel::Missing,
        "no shim is missing"
    );
    let after = status(project.rail_tree(&events).await);
    assert_eq!(after.1, before.1, "Missing leaves the Status");

    let agent = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: id.clone(),
        parent: None,
    };
    let as_agent = project.client().await;
    as_agent
        .request("daemon.identify", json!({ "actor": agent }))
        .await
        .unwrap();
    as_agent
        .request("agent.channelUp", json!({ "id": id }))
        .await
        .unwrap();
    assert_eq!(
        project.next(&mut events, next_channel).await,
        Channel::Up,
        "a late channelUp is up"
    );
}
