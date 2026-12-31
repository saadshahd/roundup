use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::Duration;

use super::{Core, here, serve, serve_timed, thread_cpu};

fn spin(work: Duration) {
    let began = thread_cpu();
    while thread_cpu().saturating_sub(began) < work {
        std::hint::black_box(0u64);
    }
}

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
    let slow: super::Job<()> = (site, Box::new(|()| spin(Duration::from_millis(60))));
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

#[tokio::test]
async fn oc13229a_a_paused_owner_is_not_a_slow_closure() {
    let cpu = Arc::new(AtomicU64::new(0));
    let clock = {
        let cpu = Arc::clone(&cpu);
        move || Duration::from_millis(cpu.load(Ordering::SeqCst))
    };
    let (jobs, queue) = tokio::sync::mpsc::channel(2);
    let owner = std::thread::Builder::new()
        .spawn(move || serve_timed((), queue, Some(super::SLOW), clock))
        .unwrap();
    let (reply, answer) = tokio::sync::oneshot::channel();
    let paused: super::Job<()> = (
        here!(),
        Box::new(move |()| {
            reply.send(7).unwrap();
        }),
    );
    jobs.send(paused).await.ok().unwrap();
    assert_eq!(answer.await.unwrap(), 7, "a pause is not slow work");

    let busy: super::Job<()> = (
        here!(),
        Box::new(move |()| {
            cpu.fetch_add(60, Ordering::SeqCst);
        }),
    );
    jobs.send(busy).await.ok().unwrap();
    drop(jobs);
    let payload = owner.join().unwrap_err();
    let message = payload.downcast_ref::<String>().unwrap();
    assert!(message.contains("core/tests.rs"), "{message}");
    assert!(message.contains("kept the owner"), "{message}");
}

#[tokio::test]
async fn oc13229b_a_stopped_owner_fails_every_waiting_caller() {
    let core = Core::start_with((), 8, Some(Duration::ZERO)).unwrap();
    let trip = tokio::spawn({
        let core = core.clone();
        async move {
            core.call(here!(), |()| spin(Duration::from_millis(2)))
                .await
        }
    });
    let queued = tokio::spawn({
        let core = core.clone();
        async move { core.call(here!(), |()| ()).await }
    });
    let mut calls = vec![queued];
    for _ in 0..5 {
        let core = core.clone();
        calls.push(tokio::spawn(
            async move { core.call(here!(), |()| ()).await },
        ));
    }
    tokio::time::timeout(Duration::from_secs(1), trip)
        .await
        .expect("the tripping call replies")
        .unwrap();
    for call in calls {
        let outcome = tokio::time::timeout(Duration::from_secs(1), call)
            .await
            .expect("no caller waits forever");
        let payload = outcome.unwrap_err().into_panic();
        let message = payload.downcast_ref::<String>().unwrap();
        assert!(
            message.contains("rupd-core stopped, called from"),
            "{message}"
        );
    }
}
