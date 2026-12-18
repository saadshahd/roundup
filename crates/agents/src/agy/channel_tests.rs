use super::tests::recorded;
use crate::Observation;

#[tokio::test(start_paused = true)]
async fn ay22_a_first_hook_signal_moves_an_agy_channel_to_up() {
    use crate::agent::Runs;
    use contracts::agent::Channel;
    use contracts::{Actor, EventData};

    let mut watched = crate::tests::Watched::named();
    let shared = &watched.shared;
    let channel = |shared: &crate::Shared| crate::events::channel_in(shared.runs().agent("7013"));
    shared.set_channel(Actor::daemon(), "7013", "1", Channel::Missing);
    assert_eq!(channel(shared), Some(Channel::Missing));

    shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(recorded("SessionStart")),
        )
        .unwrap();
    assert_eq!(channel(shared), Some(Channel::Up));
    shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(recorded("PreInvocation")),
        )
        .unwrap();
    shared.set_channel(Actor::daemon(), "7013", "1", Channel::Missing);
    assert_eq!(channel(shared), Some(Channel::Up));

    let mut moves = Vec::new();
    while let Ok(Ok(event)) =
        tokio::time::timeout(std::time::Duration::from_millis(1), watched.events.recv()).await
    {
        if let EventData::AgentChannel(change) = &event.data {
            moves.push(change.channel);
        }
    }
    assert_eq!(moves, [Channel::Missing, Channel::Up]);
}
