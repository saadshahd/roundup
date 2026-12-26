use crate::fake_github;
use std::process::Command;
use std::time::Duration;

use contracts::ci::{CiKind, CiReport};
use fake_github::{FakeGithub, git, report};
use rupd::github_channel::Channel;
use serde_json::json;

const TICK: Duration = Duration::from_millis(40);

fn channel(fake: &FakeGithub) -> Channel {
    Channel::with_gh(fake.project(), fake.gh().into(), TICK)
}

fn status(label: &str) -> serde_json::Value {
    json!({"type": "status", "status_kind": "working", "label": label})
}

fn ids(seen: &[CiReport]) -> Vec<String> {
    seen.iter().map(|r| r.report.clone()).collect()
}

#[tokio::test]
async fn hu12a_one_listing_call_per_repo_with_etags() {
    let fake = FakeGithub::new();
    fake.push_reports(
        "k1",
        "a",
        &[
            report("h1", "k1", "a", 2, status("two")),
            report("h1", "k1", "a", 1, status("one")),
        ],
    );
    fake.push_reports("k2", "b", &[report("h2", "k2", "b", 1, status("x"))]);
    let seen = std::cell::RefCell::new(Vec::new());
    let mut apply = |r: CiReport| {
        seen.borrow_mut().push(r);
        std::future::ready(Ok(()))
    };
    let mut channel = channel(&fake);
    channel.watch("h1");
    channel.watch("h2");
    channel.poll(&mut apply).await.unwrap();
    assert_eq!(fake.listings().len(), 1, "two runs, one call");
    assert!(!fake.listings()[0].contains("If-None-Match"));
    assert_eq!(ids(&seen.borrow()), ["k1/a:1", "k1/a:2", "k2/b:1"]);

    channel.poll(&mut apply).await.unwrap();
    let listings = fake.listings();
    assert_eq!(listings.len(), 3, "one call per unfinished run");
    channel.poll(&mut apply).await.unwrap();
    let listings = fake.listings();
    assert_eq!(listings.len(), 5);
    assert!(listings[3].contains("If-None-Match"), "{listings:?}");
    assert_eq!(seen.borrow().len(), 3, "a 304 hands nothing");

    fake.push_reports(
        "k1",
        "a",
        &[
            report("h1", "k1", "a", 1, status("one")),
            report("h1", "k1", "a", 2, status("two")),
            report("h1", "k1", "a", 3, status("three")),
        ],
    );
    let mut later = Vec::new();
    channel
        .poll(&mut |r: CiReport| {
            later.push(r.report.clone());
            std::future::ready(Ok(()))
        })
        .await
        .unwrap();
    assert_eq!(
        later,
        ["k1/a:3"],
        "a changed ref hands only its new reports"
    );
}

#[tokio::test]
async fn hu12a_reports_are_fetched_by_git() {
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[report("h1", "k1", "a", 1, status("one"))]);
    let mut channel = channel(&fake);
    channel
        .poll(&mut |_: CiReport| std::future::ready(Ok(())))
        .await
        .unwrap();
    let fetched = git(
        &fake.project(),
        &["show", "refs/roundup/read/k1/a:reports.jsonl"],
    );
    assert!(fetched.contains("k1/a:1"));
    assert!(fake.calls().iter().all(|call| call.starts_with("api -i ")));
}

#[tokio::test]
async fn hu12a_a_cut_off_run_counts_as_unfinished() {
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[report("h1", "k1", "a", 1, status("one"))]);
    let mut channel = channel(&fake);
    channel.watch("h1");
    let mut count = 0;
    let ended = tokio::time::timeout(
        TICK * 8,
        channel.run(&mut |_: CiReport| {
            count += 1;
            std::future::ready(Ok(()))
        }),
    )
    .await;
    assert!(ended.is_err(), "reading goes on with no last report");
    assert!(channel.unfinished());
    assert_eq!(count, 1);
    assert!(fake.listings().len() >= 4, "{:?}", fake.listings());
}

#[tokio::test]
async fn hu12a_reading_stops_after_the_last_report_is_applied() {
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[report("h1", "k1", "a", 1, status("one"))]);
    let mut channel = channel(&fake);
    channel.watch("h1");
    let later = async {
        tokio::time::sleep(TICK * 3).await;
        fake.push_reports(
            "k1",
            "a",
            &[
                report("h1", "k1", "a", 1, status("one")),
                report("h1", "k1", "a", 2, json!({"type": "landed"})),
            ],
        );
    };
    let mut kinds = Vec::new();
    let mut apply = |r: CiReport| {
        kinds.push(r.kind);
        std::future::ready(Ok(()))
    };
    let read = tokio::time::timeout(TICK * 40, channel.run(&mut apply));
    let (done, ()) = tokio::join!(read, later);
    done.expect("reading ended by itself").unwrap();
    drop(apply);
    assert_eq!(kinds.last(), Some(&CiKind::Landed));
    let listed = fake.listings().len();
    assert!(listed >= 2);
    tokio::time::sleep(TICK * 5).await;
    assert_eq!(
        fake.listings().len(),
        listed,
        "no listing after the last report"
    );
}

#[tokio::test]
async fn hu12a_a_hold_ended_with_no_run_left_stops_reading() {
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[report("h1", "k1", "a", 1, status("one"))]);
    let mut channel = channel(&fake);
    channel.watch("h1");
    assert!(channel.unfinished());
    channel.ended("h1");
    assert!(!channel.unfinished());
    let mut apply = |_: CiReport| std::future::ready(Ok(()));
    let read = tokio::time::timeout(TICK * 40, channel.run(&mut apply));
    read.await.expect("reading ended by itself").unwrap();
    assert_eq!(fake.listings().len(), 1);
}

#[tokio::test]
async fn hu12a_the_fake_github_serves_refs_dispatch_and_cancel() {
    let fake = FakeGithub::new();
    fake.push_reports("k1", "a", &[report("h1", "k1", "a", 1, status("one"))]);
    let gh = |args: &[&str]| {
        Command::new(fake.gh())
            .args(args)
            .current_dir(fake.project())
            .output()
            .unwrap()
    };
    let list = [
        "api",
        "-i",
        "repos/{owner}/{repo}/git/matching-refs/roundup/runs/",
    ];
    let first = gh(&list);
    let text = String::from_utf8(first.stdout).unwrap();
    assert!(text.contains("refs/roundup/runs/k1/a"), "{text}");
    let etag = text
        .lines()
        .find_map(|l| l.strip_prefix("Etag: "))
        .unwrap()
        .trim()
        .to_owned();
    let header = format!("If-None-Match: {etag}");
    let again = gh(&[list[0], list[1], list[2], "-H", &header]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("304"));
    assert!(
        gh(&["workflow", "run", "roundup-ci.yml", "-f", "key=k1"])
            .status
            .success()
    );
    assert!(gh(&["run", "cancel", "42"]).status.success());
    let calls = fake.calls();
    assert!(calls.contains(&"workflow run roundup-ci.yml -f key=k1".to_owned()));
    assert!(calls.contains(&"run cancel 42".to_owned()));
}

#[tokio::test]
async fn oc8711d_a_poll_requests_only_unfinished_runs() {
    let fake = FakeGithub::new();
    fake.push_reports(
        "done0",
        "a",
        &[report("h0", "done0", "a", 1, json!({"type": "landed"}))],
    );
    let landed = git(&fake.origin(), &["rev-parse", "refs/roundup/runs/done0/a"]);
    let updates: String = (1..1000)
        .map(|n| format!("update refs/roundup/runs/done{n}/a {landed}\n"))
        .collect();
    let mut update = Command::new("git")
        .args(["update-ref", "--stdin"])
        .current_dir(fake.origin())
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut update.stdin.take().unwrap(), updates.as_bytes()).unwrap();
    assert!(update.wait().unwrap().success());
    fake.push_reports("live", "a", &[report("h1", "live", "a", 1, status("one"))]);
    let mut channel = channel(&fake);
    channel.watch("h1");
    let mut apply = |_: CiReport| std::future::ready(Ok(()));
    channel.poll(&mut apply).await.unwrap();
    channel.poll(&mut apply).await.unwrap();
    let listings = fake.listings();
    assert!(listings[0].ends_with("roundup/runs/"), "{listings:?}");
    assert!(listings[1].contains("roundup/runs/live/"), "{listings:?}");
    assert!(!listings[1].contains("done"), "{listings:?}");
    fake.push_reports(
        "live",
        "a",
        &[
            report("h1", "live", "a", 1, status("one")),
            report("h1", "live", "a", 2, json!({"type": "landed"})),
        ],
    );
    channel.poll(&mut apply).await.unwrap();
    assert!(!channel.unfinished());
}

#[tokio::test]
async fn oc8711j_a_hold_watched_again_is_polled_under_its_new_run_key() {
    let fake = FakeGithub::new();
    fake.push_reports(
        "old",
        "a",
        &[report("h1", "old", "a", 1, json!({"type": "landed"}))],
    );
    let mut channel = channel(&fake);
    channel.watch("h1");
    let seen = std::cell::RefCell::new(Vec::new());
    let mut apply = |r: CiReport| {
        seen.borrow_mut().push(r.report.clone());
        std::future::ready(Ok(()))
    };
    channel.poll(&mut apply).await.unwrap();
    assert!(!channel.unfinished());

    fake.push_reports("new", "a", &[report("h1", "new", "a", 1, status("again"))]);
    channel.watch("h1");
    channel.poll(&mut apply).await.unwrap();
    assert_eq!(seen.borrow().last().unwrap(), "new/a:1");
    assert!(channel.unfinished());

    let before = fake.listings().len();
    channel.poll(&mut apply).await.unwrap();
    let listings = fake.listings();
    assert_eq!(listings.len(), before + 1);
    assert!(
        listings[before].contains("roundup/runs/new/"),
        "{listings:?}"
    );
}
