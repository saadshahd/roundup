use super::*;

async fn fill_window(h: &Pushes) {
    for n in 0..8 {
        h.push(&entry("early", n)).await;
    }
}

#[tokio::test]
async fn ga11166b_a_released_update_for_a_removed_child_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    fill_window(&h).await;
    h.push(&entry("gone-a", 1)).await;
    h.push(&entry("kept", 2)).await;
    h.push(&entry("gone-b", 3)).await;
    h.rail
        .0
        .lock()
        .unwrap()
        .retain(|node| !node.id.starts_with("gone"));

    h.at(60_000).await;
    let sent = h.standing().await.pop().unwrap();
    assert!(
        sent.body.starts_with("[digest] [1 updates kept back]\n"),
        "{}",
        sent.body
    );
    assert_eq!(
        h.pl(&sent)
            .entries()
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["kept"]
    );
    assert!(!sent.body.contains("gone"));

    fill_window(&h).await;
    h.push(&entry("gone-c", 4)).await;
    h.push(&entry("gone-d", 5)).await;
    let before = h.standing().await.len();
    h.rail
        .0
        .lock()
        .unwrap()
        .retain(|node| !node.id.starts_with("gone"));
    h.at(120_000).await;
    h.at(180_000).await;
    for sent in h.standing().await.iter().skip(before) {
        assert!(!sent.body.contains("gone"), "{}", sent.body);
    }
}

#[tokio::test]
async fn ga11166b_a_released_update_for_a_live_child_is_still_sent() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    fill_window(&h).await;
    h.push(&entry("live", 1)).await;
    h.push(&end_entry("ended")).await;

    h.at(60_000).await;
    let sent = h.standing().await.pop().unwrap();
    assert!(
        sent.body.starts_with("[digest] [2 updates kept back]\n"),
        "{}",
        sent.body
    );
    let mut names: Vec<_> = h
        .pl(&sent)
        .entries()
        .iter()
        .map(|e| e.name.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["ended", "live"]);
}
