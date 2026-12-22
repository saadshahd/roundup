#![allow(clippy::unwrap_used)]
use super::*;

#[tokio::test(start_paused = true)]
async fn dl11566c_a_watched_worktree_is_listed_once_until_its_watch_reports_a_change() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    let id = &fixture.ids[0];
    let kept = fixture
        .shared
        .worktree_holds
        .kept
        .lock()
        .unwrap()
        .remove(id)
        .unwrap();
    let root = PathBuf::from(&kept.record.path);
    let stream = crate::file_stream::Stream::new(
        Box::new(Arming {
            write: Mutex::new(None),
        }),
        None,
    );
    fixture
        .shared
        .hold_worktree_on(Some(&stream), id, kept.record, kept.state, kept.fold);
    let lists = || {
        let diffs = || {
            spawn_rows()
                .into_iter()
                .find(|(name, _)| name == "git diff")
                .map_or(0, |(_, calls)| calls)
        };
        let before = diffs();
        fixture.shared.git.list_before(&root, &[]);
        diffs() - before
    };
    fixture
        .until("the armed watch keeps the listing", || lists() == 0)
        .await;
    assert_eq!(lists(), 0);
    fixture
        .shared
        .worktree_holds
        .kept
        .lock()
        .unwrap()
        .remove(id);
    assert_eq!((lists(), lists()), (1, 1), "nobody watches it now");
}
