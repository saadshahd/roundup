use super::*;

fn reviews(bin: &tempfile::TempDir, head: &str, items: &[(&str, &str)]) {
    let rows: Vec<String> = items
        .iter()
        .map(|(user, state)| {
            format!(
                r#"{{"user":{{"login":"{user}"}},"state":"{state}","html_url":"https://r/{user}","commit_id":"{head}"}}"#
            )
        })
        .collect();
    put(bin, "reviews", &format!("[{}]", rows.join(",")));
}

fn ended(bin: &tempfile::TempDir, merged_at: Option<&str>) {
    let merged = merged_at.map_or("null".to_owned(), |at| format!("\"{at}\""));
    put(
        bin,
        "pull",
        &format!(
            r#"{{"number":7,"state":"closed","draft":false,"html_url":"https://x/7","head":{{"ref":"b","sha":"h1"}},"base":{{"ref":"main","sha":"m"}},"mergeable_state":"clean","merged_at":{merged}}}"#
        ),
    );
}

fn linked_host() -> Fake {
    let host = Fake::default();
    host.linked.lock().push((7, 3));
    host
}

#[tokio::test]
async fn hu148_a_change_sends_a_pr_frame_with_every_field() {
    let (bin, project) = gh();
    require(&bin, &["a", "b", "c"]);
    pull(&bin, "h1", false, "clean");
    runs(
        &bin,
        &[
            ("a", "completed", "success"),
            ("b", "completed", "failure"),
            ("c", "in_progress", ""),
        ],
    );
    reviews(&bin, "h1", &[("u", "APPROVED")]);
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let heard = host.heard.lock();
    assert_eq!(heard.len(), 1);
    let (todo, report) = &heard[0];
    assert_eq!(*todo, 3);
    assert_eq!(report.number, 7);
    assert_eq!(report.head, "h1");
    assert_eq!(report.state, PrStanding::Failed);
    assert!(report.approved);
    assert_eq!(report.passed, ["a"]);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].name, "b");
    assert_eq!(report.failed[0].link, "https://ci/b");
    assert_eq!(report.running, ["c"]);
}

#[tokio::test]
async fn hu148_the_state_is_the_first_that_fits() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    pull(&bin, "h1", false, "dirty");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[0].1.state, PrStanding::Conflicts);
    pull(&bin, "h1", false, "behind");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[1].1.state, PrStanding::Behind);
    failing(&bin, "h1");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[2].1.state, PrStanding::Failed);
}

#[tokio::test]
async fn hu148_a_hidden_change_request_keeps_its_link() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    reviews(&bin, "h1", &[("u", "CHANGES_REQUESTED")]);
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let report = host.heard.lock()[0].1.clone();
    assert_eq!(report.state, PrStanding::Failed);
    assert_eq!(report.changes, ["https://r/u"]);
    assert!(!report.approved);
}

#[tokio::test]
async fn hu148_an_unchanged_pr_sends_nothing() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[0].1.state, PrStanding::Waiting);
    pull(&bin, "h2", false, "clean");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock().len(), 2);
}

#[tokio::test]
async fn hu148_linking_a_pr_starts_the_one_watch() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    assert!(set.all().is_empty());
    round(&set, project.path(), &host).await;
    assert_eq!(set.all().len(), 1);
    set.watching(7, "agent", None);
    assert_eq!(set.all().len(), 1);
    assert_eq!(set.all()[0].owner.as_deref(), Some("agent"));
}

#[tokio::test]
async fn hu148_the_review_read_is_one_more_call_in_the_round() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    assert_eq!(calls(&bin, "/reviews"), 1);
    let (alone, plain) = (watches(&tempfile::tempdir().unwrap()), Fake::default());
    alone.watching(7, "agent", None);
    round(&alone, project.path(), &plain).await;
    assert_eq!(calls(&bin, "/reviews"), 1);
}

#[tokio::test]
async fn hu148_an_agents_own_pr_notes_stay() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let (set, host) = (watches(&project), linked_host());
    set.watching(7, "agent", None);
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
    assert_eq!(set.all().len(), 1);
}

#[tokio::test]
async fn hu149_a_merge_and_a_close_send_one_frame() {
    let (bin, project) = gh();
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    {
        let heard = host.heard.lock();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].1.state, PrStanding::Merged);
        assert_eq!(
            heard[0].1.merged_at.as_deref(),
            Some("2026-12-27T10:00:00Z")
        );
    }
    ended(&bin, None);
    let (closed, other) = (watches(&project), linked_host());
    round(&closed, project.path(), &other).await;
    round(&closed, project.path(), &other).await;
    assert_eq!(other.heard.lock().len(), 1);
    assert_eq!(other.heard.lock()[0].1.state, PrStanding::Closed);
}

#[tokio::test]
async fn hu149_merged_carries_time_approval_and_checks() {
    let (bin, project) = gh();
    require(&bin, &["a"]);
    runs(&bin, &[("a", "completed", "success")]);
    reviews(&bin, "h1", &[("u", "APPROVED")]);
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let report = host.heard.lock()[0].1.clone();
    assert!(report.approved);
    assert_eq!(report.passed, ["a"]);
    assert_eq!(report.merged_at.as_deref(), Some("2026-12-27T10:00:00Z"));
}

#[tokio::test]
async fn hu149_an_agents_merged_pr_leaves_the_watch() {
    let (bin, project) = gh();
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), Fake::default());
    set.watching(7, "agent", None);
    round(&set, project.path(), &host).await;
    assert!(set.all().is_empty());
    assert!(host.heard.lock().is_empty());
    assert!(host.notes.lock().is_empty());
}

#[test]
fn hu148_no_second_watch_or_timer() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let watch = std::fs::read_to_string(root.join("src/pr_watch.rs")).unwrap();
    let production = watch.split("#[cfg(test)]").next().unwrap();
    assert_eq!(production.matches("sleep_until").count(), 1);
    assert_eq!(production.matches("interval(").count(), 0);
    let hum = root.join("../../extensions/hum/src");
    let mut stack = vec![hum];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for token in ["checkPr", "prView", "prStatus"] {
                assert!(!text.contains(token), "{token} in {}", path.display());
            }
        }
    }
}

#[tokio::test]
async fn hu148_a_hum_owned_pr_sends_no_agent_note_once_hum_follows_it() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn hu149_two_readers_send_one_frame() {
    let (bin, project) = gh();
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let first = host.heard.lock()[0].1.clone();
    host.linked.lock().clear();
    round(&set, project.path(), &host).await;
    assert_eq!(first.state, PrStanding::Merged);
}

#[tokio::test]
async fn hu149_a_start_sends_current_states_and_untaken_ends() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    set.unhear(&[3]);
    round(&set, project.path(), &host).await;
    let heard = host.heard.lock();
    assert_eq!(heard.len(), 2);
    assert_eq!(heard[1].1, heard[0].1);
}

#[tokio::test]
async fn hu149_a_restart_of_both_loses_no_end() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let reopened = watches(&project);
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    round(&reopened, project.path(), &host).await;
    let heard = host.heard.lock();
    assert_eq!(heard.len(), 2);
    assert_eq!(heard[1].1.state, PrStanding::Merged);
}

#[tokio::test]
async fn hu149_a_hand_merge_is_learned_at_the_next_read() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    assert!(!round(&set, project.path(), &host).await.refused);
    let settled = calls(&bin, "api");
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    assert_eq!(calls(&bin, "api"), settled);
    round(&set, project.path(), &host).await;
    let heard = host.heard.lock();
    assert_eq!(heard.len(), 2);
    assert_eq!(heard[1].1.state, PrStanding::Merged);
}

#[tokio::test]
async fn hu155_a_pr_an_extension_holds_sends_no_note_to_the_step_agent() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = linked_host();
    host.kept.lock().push(7);
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn hu155_a_pr_no_extension_holds_still_notes_the_step_agent() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = linked_host();
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
}
