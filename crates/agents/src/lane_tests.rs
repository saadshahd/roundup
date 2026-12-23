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

    let (first, second) = tokio::join!(join.run("agent", work()), join.run("agent", work()));

    assert_eq!((first, second, runs.load(Ordering::SeqCst)), (1, 1, 1));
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
