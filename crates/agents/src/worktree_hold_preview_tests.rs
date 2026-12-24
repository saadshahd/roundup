#![allow(clippy::unwrap_used)]
use super::*;

#[tokio::test(start_paused = true)]
async fn cdc4_a_preview_of_held_states_starts_no_git_process() {
    let fixture = Fixture::new(3, no_pull(), false).await;
    for id in &fixture.ids {
        fixture.agents.worktree_state(id, false).await.unwrap();
    }
    let nodes: Vec<_> = fixture
        .ids
        .iter()
        .map(|id| fixture.shared.node(id).unwrap())
        .collect();
    let before = spawn_calls();
    for node in &nodes {
        fixture
            .agents
            .held_unmerged(node, crate::ClearFacts::default())
            .await
            .unwrap();
    }
    assert_eq!(spawn_calls(), before, "{:?}", spawn_rows());
}
