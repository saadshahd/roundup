use super::*;
use crate::github_fold::GithubFold;
use crate::pr_checks::tests::{Gh, HEAD};
use std::time::Duration;

const URL: &str = "https://github.com/acme/widgets/pull/42";

fn fold(gh: &Gh) -> GithubFold {
    GithubFold::with_gh(gh.gh(), Duration::from_secs(5))
}

fn gh() -> Gh {
    Gh::new(URL, HEAD, &[("check", "success")], &["check"])
}

#[test]
fn kc12244a_locked_starts_no_gh() {
    let gh = gh();
    stand_in(true);
    let folded = fold(&gh).ask("agent", gh.dir.path(), "work", 1);
    assert!(folded.pull.is_none() && folded.evidence.is_none());
    assert!(gh.calls().is_empty());
}

#[test]
fn kc12244a_unlocked_runs_gh() {
    let gh = gh();
    stand_in(false);
    let folded = fold(&gh).ask("agent", gh.dir.path(), "work", 1);
    assert!(folded.pull.is_some());
    assert!(!gh.calls().is_empty());
}

#[test]
fn kc12244b_an_unreadable_status_is_unlocked() {
    assert!(!locked());
}

#[tokio::test(start_paused = true)]
async fn kc12244c_unlock_releases_paused_reads_within_10s() {
    let state = stand_in(true);
    let waiting = tokio::spawn(wait_while_paused());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!waiting.is_finished());
    state.set_locked(false);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(waiting.is_finished());
}

#[tokio::test(start_paused = true)]
async fn kc12244c_a_paused_read_polls_no_gh_while_locked() {
    let state = stand_in(true);
    let waiting = tokio::spawn(wait_while_paused());
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(state.looks() <= 6);
    waiting.abort();
}

#[tokio::test(start_paused = true)]
async fn kc12244c_many_paused_reads_look_once_a_second() {
    let state = stand_in(true);
    let waiting: Vec<_> = (0..20).map(|_| tokio::spawn(wait_while_paused())).collect();
    tokio::time::sleep(Duration::from_millis(5500)).await;
    for _ in 0..20 {
        assert!(paused());
    }
    assert!(state.looks() <= 6, "{}", state.looks());
    state.set_locked(false);
    for read in waiting {
        tokio::time::timeout(Duration::from_secs(10), read)
            .await
            .unwrap()
            .unwrap();
    }
}

#[test]
fn kc12244d_token_in_the_environment_is_not_paused() {
    let dir = tempfile::tempdir().unwrap();
    let with = |name: &'static str| move |asked: &str| (asked == name).then(|| "token".to_owned());
    assert!(token_outside_keychain(with("GH_TOKEN"), dir.path()));
    assert!(token_outside_keychain(with("GITHUB_TOKEN"), dir.path()));
    assert!(!token_outside_keychain(|_| None, dir.path()));
}

#[test]
fn kc12244d_a_plain_hosts_file_token_is_not_paused() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!token_outside_keychain(|_| None, dir.path()));
    std::fs::write(
        dir.path().join("hosts.yml"),
        "github.com:\n    user: me\n    git_protocol: https\n",
    )
    .unwrap();
    assert!(!token_outside_keychain(|_| None, dir.path()));
    std::fs::write(
        dir.path().join("hosts.yml"),
        "github.com:\n    oauth_token: gho_x\n    user: me\n",
    )
    .unwrap();
    assert!(token_outside_keychain(|_| None, dir.path()));
}

#[test]
fn kc12244e_a_paused_read_keeps_the_last_state() {
    let gh = gh();
    let state = stand_in(false);
    let fold = fold(&gh);
    let before = fold.ask("agent", gh.dir.path(), "work", 1);
    assert!(before.pull.is_some());
    let calls = gh.calls().len();
    state.set_locked(true);
    let paused = fold.ask("agent", gh.dir.path(), "work", 2);
    assert_eq!(paused, before);
    assert_eq!(fold.folded("agent"), Some(before));
    assert_eq!(gh.calls().len(), calls);
}

static LINES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Count;

impl log::Log for Count {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if record.args().to_string().contains("keychain") {
            LINES.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn flush(&self) {}
}

#[test]
fn kc12244e_one_log_line_per_lock() {
    log::set_logger(&Count).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let state = stand_in(true);
    for _ in 0..5 {
        assert!(paused());
    }
    assert_eq!(LINES.load(Ordering::Relaxed), 1);
    state.set_locked(false);
    assert!(!paused());
    state.set_locked(true);
    assert!(paused());
    assert_eq!(LINES.load(Ordering::Relaxed), 2);
}
