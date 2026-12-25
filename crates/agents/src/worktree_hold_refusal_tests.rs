use super::*;

#[tokio::test(start_paused = true)]
async fn grc2_each_waiting_read_runs_once_github_answers() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let now = Arc::new(std::sync::atomic::AtomicI64::new(100_000));
    let clock = {
        let now = Arc::clone(&now);
        Arc::new(move || now.load(SeqCst))
    };
    let fixture = Fixture::timed(3, through(&gh), false, clock).await;
    let first = asks(&gh);
    gh.put("refuse", "HTTP/2.0 429 Too Many Requests\n\n{}");
    for id in &fixture.ids {
        fixture.shared.worktree_holds.ask(id);
        fixture.settle().await;
    }
    assert_eq!(asks(&gh), first + 1);
    for id in &fixture.ids {
        let wire = fixture.wire(id).await;
        assert_eq!(wire["github_refusing"], json!(true), "{wire}");
        assert_eq!(wire["pr"]["stale"], json!(true), "{wire}");
    }
    std::fs::remove_file(gh.dir.path().join("refuse")).unwrap();
    now.store(220_000, SeqCst);
    tokio::time::advance(Duration::from_secs(120)).await;
    fixture
        .until("the waiting reads", || asks(&gh) >= first + 4)
        .await;
    fixture.settle().await;
    assert_eq!(asks(&gh), first + 4);
    for id in &fixture.ids {
        let wire = fixture.wire(id).await;
        assert_eq!(wire["github_refusing"], Value::Null, "{wire}");
        assert_eq!(wire["pr"]["stale"], json!(false), "{wire}");
    }
}
