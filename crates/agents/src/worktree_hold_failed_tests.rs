//! WF8928j and WF8928m through `agent.worktreeState`: the fold limit and a failed first read shared by the reads that waited.
#![allow(clippy::unwrap_used)]
use super::*;

#[tokio::test(start_paused = true)]
async fn wf8928m_a_failed_first_read_opens_no_second_fold_for_the_waiters() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    let (holds, id) = (&fixture.shared.worktree_holds, &fixture.ids[0]);
    holds.kept.lock().unwrap().remove(id);
    let record = fixture.shared.node(id).unwrap().worktree().unwrap();
    std::fs::remove_dir_all(&record.path).unwrap();
    let before = holds.opens.load(SeqCst);
    let read = || fixture.agents.worktree_state(id, false);
    let failed = <[_; 4]>::from(tokio::join!(read(), read(), read(), read()));
    assert!(failed.iter().all(|r| r.is_err() && *r == failed[0]));
    assert_eq!(holds.opens.load(SeqCst) - before, 1, "one fold");
    assert!(read().await.is_err());
    assert_eq!(
        holds.opens.load(SeqCst) - before,
        2,
        "a later read opens a new fold"
    );
}

#[tokio::test(start_paused = true)]
async fn wf8928j_a_fourth_fold_waits_while_three_run() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    let holds = &fixture.shared.worktree_holds;
    let three = u32::try_from(FOLDS).unwrap();
    let running = holds.folds.0.clone().acquire_many_owned(three).await;
    let before = holds.opens.load(SeqCst);
    let opened = || holds.opens.load(SeqCst) - before;
    let (shared, id) = (fixture.shared.clone(), fixture.ids[0].clone());
    let read = tokio::spawn(async move { shared.first_worktree_state(&id, false).await.is_ok() });
    spin(Duration::from_millis(300)).await;
    assert_eq!(opened(), 0, "a fold opened while {FOLDS} ran");
    drop(running);
    assert!(read.await.unwrap());
    assert_eq!(opened(), 1);
}
