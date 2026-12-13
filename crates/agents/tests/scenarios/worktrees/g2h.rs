use std::time::{Duration, Instant};

use super::spare::{kept_with, ready};

use super::*;

const BOUND: Duration = Duration::from_millis(500);

async fn hanging() -> (Fixture, tempfile::TempDir, PathBuf) {
    let tools = tempfile::tempdir().unwrap();
    let hang = tools.path().join("hang");
    let git = wrapped_git(
        tools.path(),
        &format!(
            "if [ -e '{}' ]; then case \"$1 $2\" in\n\
             \"diff --name-only\"|\"worktree remove\") exec sleep 30;; esac; fi\n\
             exec \"$REAL\" \"$@\"",
            hang.display()
        ),
    )
    .with_bound(BOUND);
    let f = kept_with(git, Some(r#"{"count": 1}"#));
    f.agents.keep_spares().await;
    assert_eq!(ready(&f).len(), 1);
    std::fs::write(&hang, "").unwrap();
    std::fs::write(f.dir.path().join("moved.txt"), "").unwrap();
    git_output(f.dir.path(), &["add", "moved.txt"]);
    git_output(f.dir.path(), &["commit", "-qm", "moved"]);
    (f, tools, hang)
}

fn spare_dirs(f: &Fixture) -> usize {
    std::fs::read_dir(f.dir.path().join(".roundup/spares"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .count()
}

#[tokio::test]
async fn g2h_a_hung_git_in_a_spare_refresh_ends_at_the_bound() {
    let (f, _tools, _hang) = hanging().await;
    let began = Instant::now();
    f.agents.keep_spares().await;
    assert!(began.elapsed() < BOUND * 8, "took {:?}", began.elapsed());
    assert!(
        ready(&f).iter().all(|marker| {
            std::fs::read_to_string(marker).is_ok_and(|at| {
                at.trim() == git_output(f.dir.path(), &["rev-parse", "HEAD"]).trim()
            })
        }),
        "a stale Spare stays ready: {:?}",
        ready(&f)
    );
}

#[tokio::test]
async fn g2h_a_hung_worktree_remove_ends_at_the_bound() {
    let (f, _tools, _hang) = hanging().await;
    let before = spare_dirs(&f);
    let began = Instant::now();
    f.agents.keep_spares().await;
    assert!(began.elapsed() < BOUND * 8, "took {:?}", began.elapsed());
    assert!(spare_dirs(&f) >= before.min(1));
}

#[test]
fn g2h_shutdown_does_not_wait_for_a_hung_spare_git() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (f, began) = rt.block_on(async {
        let (f, tools, _hang) = hanging().await;
        std::mem::forget(tools);
        let began = Instant::now();
        let _ = tokio::time::timeout(Duration::from_millis(200), f.agents.keep_spares()).await;
        (f, began)
    });
    drop(rt);
    assert!(began.elapsed() < BOUND * 4, "took {:?}", began.elapsed());
    drop(f);
}
