use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use super::{Core, here, serve};

#[tokio::test]
async fn oc11668c_a_full_queue_awaits_and_a_slow_closure_panics_in_test_builds() {
    let core = Core::start_with(0u32, 1, None).unwrap();
    let (release, gate) = std_mpsc::channel::<()>();
    let hold = tokio::spawn({
        let core = core.clone();
        async move {
            core.call(here!(), move |n| {
                gate.recv().unwrap();
                *n += 1;
            })
            .await
        }
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    let queued = tokio::spawn({
        let core = core.clone();
        async move { core.call(here!(), |n| *n += 10).await }
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    let waiting = tokio::spawn({
        let core = core.clone();
        async move { core.call(here!(), |n| *n).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !waiting.is_finished(),
        "a full queue must leave the sender pending"
    );

    release.send(()).unwrap();
    hold.await.unwrap();
    queued.await.unwrap();
    assert_eq!(waiting.await.unwrap(), 11, "no call is dropped");

    let (jobs, queue) = tokio::sync::mpsc::channel(1);
    let owner = std::thread::Builder::new()
        .spawn(move || serve((), queue, Some(super::SLOW)))
        .unwrap();
    let site = here!();
    let slow: super::Job<()> = (
        site,
        Box::new(|()| std::thread::sleep(Duration::from_millis(60))),
    );
    jobs.send(slow).await.ok().unwrap();
    drop(jobs);
    let payload = owner.join().unwrap_err();
    let message = payload.downcast_ref::<String>().unwrap();
    assert!(
        message.contains("core/tests.rs"),
        "names the call site: {message}"
    );
    assert!(message.contains("kept the owner"), "{message}");
}
