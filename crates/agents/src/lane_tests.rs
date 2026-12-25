use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[test]
fn ln11662a_nine_removals_delete_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let lane = {
        let (running, peak) = (Arc::clone(&running), Arc::clone(&peak));
        Deletes::start(move |aside| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            let gone = std::fs::remove_dir_all(aside);
            running.fetch_sub(1, Ordering::SeqCst);
            gone
        })
    };
    let asides: Vec<_> = (0..9)
        .map(|n| {
            let aside = dir.path().join(format!("aside-{n}"));
            std::fs::create_dir(&aside).unwrap();
            aside
        })
        .collect();

    for aside in &asides {
        lane.submit(aside.clone());
    }
    while asides[8].exists() {
        std::thread::park_timeout(Duration::from_millis(5));
    }

    assert_eq!(peak.load(Ordering::SeqCst), 1);
    assert!(asides.iter().all(|aside| !aside.exists()));
}

#[tokio::test]
async fn ln11662a_a_running_key_is_joined_not_rerun() {
    let join = Join::<usize>::default();
    let runs = AtomicUsize::new(0);
    let work = || async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        runs.fetch_add(1, Ordering::SeqCst) + 1
    };

    let (first, second, third) = tokio::join!(
        join.run("agent", work()),
        join.run("agent", work()),
        join.run("agent", work())
    );

    assert_eq!(
        (first, second, third, runs.load(Ordering::SeqCst)),
        (1, 2, 2, 2)
    );
}

#[tokio::test]
async fn ln11662a_an_agent_keyed_lane_keeps_submission_order() {
    let ordered = Ordered::default();
    let seen = Mutex::new(Vec::new());
    let job = |n: usize, wait: u64| {
        let seen = &seen;
        async move {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            seen.lock().unwrap().push(n);
        }
    };

    tokio::join!(
        ordered.run("a", job(0, 30)),
        ordered.run("a", job(1, 10)),
        ordered.run("a", job(2, 0)),
    );

    assert_eq!(*seen.lock().unwrap(), [0, 1, 2]);
}

#[tokio::test]
async fn ln11662a_a_lane_runs_no_more_than_its_permits() {
    let lane = Arc::new(Lane::new(2));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let jobs = (0..6).map(|_| {
        let (lane, running, peak) = (lane.clone(), running.clone(), peak.clone());
        tokio::spawn(async move {
            lane.blocking(move || {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(20));
                running.fetch_sub(1, Ordering::SeqCst);
            })
            .await;
        })
    });

    for job in jobs.collect::<Vec<_>>() {
        job.await.unwrap();
    }

    assert_eq!(peak.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn jn12130a_a_caller_after_completion_runs_its_own_work() {
    let join = Join::<usize>::default();
    let runs = AtomicUsize::new(0);
    let gate = Semaphore::new(0);
    let leader = join.run("agent", async {
        let _ = gate.acquire().await;
        runs.fetch_add(1, Ordering::SeqCst) + 1
    });
    let during = join.run("agent", async { runs.fetch_add(1, Ordering::SeqCst) + 1 });
    tokio::pin!(leader, during);
    assert!(poll_once(leader.as_mut()).await.is_none());
    assert!(poll_once(during.as_mut()).await.is_none());
    gate.add_permits(1);
    assert_eq!(leader.await, 1);
    assert_eq!(during.await, 2);

    let after = join
        .run("agent", async { runs.fetch_add(1, Ordering::SeqCst) + 1 })
        .await;

    assert_eq!((after, runs.load(Ordering::SeqCst)), (3, 3));
}

async fn poll_once<F: Future>(mut fut: std::pin::Pin<&mut F>) -> Option<F::Output> {
    std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
        std::task::Poll::Ready(out) => std::task::Poll::Ready(Some(out)),
        std::task::Poll::Pending => std::task::Poll::Ready(None),
    })
    .await
}

#[tokio::test]
async fn jn12130a_callers_during_the_run_share_one_more_read() {
    let join = Join::<usize>::default();
    let runs = AtomicUsize::new(0);
    let work = || async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        runs.fetch_add(1, Ordering::SeqCst) + 1
    };

    let (first, second, third) = tokio::join!(
        join.run("agent", work()),
        join.run("agent", work()),
        join.run("agent", work())
    );

    assert_eq!(
        (first, second, third, runs.load(Ordering::SeqCst)),
        (1, 2, 2, 2)
    );
}

#[tokio::test]
async fn jn12130a_owned_changes_after_a_write_sees_the_write() {
    let join = Join::<usize>::default();
    let tree = AtomicUsize::new(0);
    let read = || async {
        let seen = tree.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(50)).await;
        seen
    };

    let earlier = join.run("agent", read());
    let later = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        tree.store(1, Ordering::SeqCst);
        join.run("agent", read()).await
    };
    let (earlier, later) = tokio::join!(earlier, later);

    assert_eq!((earlier, later), (0, 1));
}

#[tokio::test]
async fn cho1h_lane_wait_is_not_counted_against_the_bound() {
    let lane = Arc::new(Lane::new(1));
    let running = {
        let lane = Arc::clone(&lane);
        tokio::spawn(async move {
            lane.blocking(|| std::thread::sleep(Duration::from_millis(300)))
                .await;
        })
    };
    tokio::task::yield_now().await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let git = crate::worktree::Git::from_env().with_bound(Duration::from_millis(150));
    let started = std::time::Instant::now();
    let waited = lane
        .blocking(move || {
            let late = git.bounded();
            late.owned_groups(std::path::Path::new("/"), &[]).len()
        })
        .await;
    running.await.unwrap();
    assert!(started.elapsed() > Duration::from_millis(150));
    assert_eq!(waited, 0);
}
