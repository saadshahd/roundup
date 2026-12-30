#![allow(clippy::unwrap_used)]
use super::*;

impl Fixture {
    async fn without_file_events(count: usize) -> Self {
        let mut fixture = Self::unread(count, no_pull(), false, Arc::new(|| 100_000));
        let shared = &fixture.shared;
        assert!(shared.worktree_holds.refs.set(Vec::new()).is_ok());
        let backend = Arming {
            write: Mutex::new(None),
        };
        let stream = Stream::new(Box::new(backend), None);
        for id in &fixture.ids {
            let record = shared.node(id).unwrap().worktree().unwrap();
            let (state, fold) = shared.first_worktree_state(id, false).await.unwrap();
            shared.hold_worktree_on(Some(&stream), id, record, state, fold);
        }
        let (armed, all_armed) = std::sync::mpsc::channel();
        let last = stream.register(&fixture.repo, Scope::Tree, move |_| {
            let _ = armed.send(());
        });
        all_armed.recv_timeout(Duration::from_secs(20)).unwrap();
        fixture._armed = Some(last);
        fixture.settle().await;
        fixture
    }
}

async fn one_read(fixture: &Fixture) -> (crate::worktree::FoldReads, u64, usize, usize) {
    let id = &fixture.ids[0];
    let (reads, spawns) = (fixture.reads(id), spawn_calls());
    let clock = crate::core::clock::freeze();
    let region = stats_alloc::Region::new(crate::ALLOCATOR);
    let state = fixture.agents.worktree_state(id, false).await.unwrap();
    let bytes = region.change().bytes_allocated;
    drop(clock);
    let reply = serde_json::to_vec(&state).unwrap().len();
    assert_eq!(fixture.reads(id), reads);
    (reads, spawn_calls() - spawns, bytes, reply)
}

#[tokio::test(start_paused = true)]
async fn wf8928e_worktree_state_cost_is_flat_in_worktree_count() {
    let one = Fixture::without_file_events(1).await;
    let many = Fixture::without_file_events(49).await;
    let (_, one_spawns, one_bytes, one_reply) = one_read(&one).await;
    let (_, many_spawns, many_bytes, many_reply) = one_read(&many).await;
    assert_eq!((one_spawns, many_spawns), (0, 0));
    assert_eq!(one_reply, many_reply);
    assert_eq!(one_bytes, many_bytes);
}
