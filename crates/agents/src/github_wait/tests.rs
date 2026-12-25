#![allow(clippy::unwrap_used)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::github_fold::{Folded, GithubFold};
use crate::pr_checks::Evidence;
use crate::pr_checks::tests::{Gh, HEAD};

const RECORDED: &str = r#"{"message": "API rate limit exceeded for user ID N. If you reach out to GitHub Support for help, please include the request ID R and timestamp T UTC. (cut)", "documentation_url": "https://docs.github.com/en/rest/using-the-rest-api/getting-started-with-the-rest-api#rate-limiting", "status": "403"}"#;
const FORBIDDEN: &str = r#"{"message":"Resource not accessible by integration","status":"403"}"#;

fn gh() -> Gh {
    Gh::new(
        "https://github.com/acme/widgets/pull/42",
        HEAD,
        &[("check", "success")],
        &["check"],
    )
}

fn fold(gh: &Gh) -> GithubFold {
    GithubFold::with_gh(gh.gh(), Duration::from_secs(5))
}

fn ask(fold: &GithubFold, gh: &Gh, id: &str, now: u64) -> Folded {
    fold.ask(id, gh.dir.path(), "work", now)
}

fn refuse(gh: &Gh, status: u16, headers: &str, body: &str) {
    gh.put(
        "refuse",
        &format!("HTTP/2.0 {status} No\n{headers}\n{body}"),
    );
}

fn answer(gh: &Gh) {
    std::fs::remove_file(gh.dir.path().join("refuse")).unwrap();
}

#[test]
fn grc1_a_refusal_keeps_the_pr_and_an_answer_clears_it() {
    for (status, headers, body) in [
        (429, "", "{}"),
        (403, "Retry-After: 60\n", "{}"),
        (403, "X-RateLimit-Remaining: 0\n", "{}"),
        (403, "", RECORDED),
    ] {
        let gh = gh();
        let fold = fold(&gh);
        let read = ask(&fold, &gh, "a", 0);
        refuse(&gh, status, headers, body);
        let refused = ask(&fold, &gh, "a", 0);
        assert!(refused.owed && refused.behind, "{status} {headers}");
        assert_eq!((refused.pull, refused.ci), (read.pull, read.ci));
        answer(&gh);
        let unchanged = ask(&fold, &gh, "a", 1_000);
        assert!(!unchanged.owed && !unchanged.behind, "{status} {headers}");
    }
}

#[test]
fn grc1_a_missing_permission_is_no_refusal_and_starts_no_wait() {
    let gh = gh();
    let fold = fold(&gh);
    ask(&fold, &gh, "a", 0);
    refuse(&gh, 403, "X-RateLimit-Remaining: 4000\n", FORBIDDEN);
    let calls = gh.calls().len();
    assert!(!ask(&fold, &gh, "a", 0).owed);
    assert!(!ask(&fold, &gh, "a", 0).owed);
    assert_eq!(gh.calls().len(), calls + 2);
}

#[test]
fn grc2_the_wait_is_retry_after_then_the_reset_then_a_growing_one() {
    for (headers, waits) in [
        (
            "Retry-After: 30\nX-RateLimit-Remaining: 0\nX-RateLimit-Reset: 9000\n",
            &[30, 30][..],
        ),
        (
            "X-RateLimit-Remaining: 0\nX-RateLimit-Reset: 500\n",
            &[500][..],
        ),
        ("", &[120, 240, 480, 900, 900][..]),
    ] {
        let gh = gh();
        let fold = fold(&gh);
        ask(&fold, &gh, "a", 0);
        refuse(&gh, 429, headers, "{}");
        let mut now = 0;
        ask(&fold, &gh, "a", now);
        for wait in waits {
            let due = if headers.contains("Reset: 500") {
                *wait
            } else {
                now + wait
            };
            let calls = gh.calls().len();
            ask(&fold, &gh, "a", due - 1);
            assert_eq!(gh.calls().len(), calls, "{headers} {due}");
            ask(&fold, &gh, "a", due);
            assert_eq!(gh.calls().len(), calls + 1, "{headers} {due}");
            now = due;
        }
    }
}

#[test]
fn grc2_refusals_until_minute_41_take_five_test_reads() {
    let gh = gh();
    let fold = fold(&gh);
    let agents = ["a", "b", "c"];
    for id in agents {
        ask(&fold, &gh, id, 0);
    }
    refuse(&gh, 403, "", RECORDED);
    let mut tried = Vec::new();
    for minute in 0..=44 {
        if minute == 42 {
            answer(&gh);
        }
        for id in agents {
            let before = gh.calls().len();
            ask(&fold, &gh, id, minute * 60);
            let calls = gh.calls().len() - before;
            if calls > 0 && minute < 44 {
                assert_eq!(calls, 1, "minute {minute}");
            }
            if calls > 0 && id == "a" {
                tried.push(minute);
            }
        }
    }
    assert_eq!(tried, [0, 2, 6, 14, 29, 44]);
}

#[test]
fn grc2_one_read_tests_alone_and_another_failure_waits_two_minutes() {
    let wait = GithubWait::default();
    wait.enter(0)
        .unwrap()
        .end(Some(Gap::Limited(Limit::Unsaid)));
    assert!(wait.enter(119).is_none());
    let test = wait.enter(120).unwrap();
    assert!(wait.enter(120).is_none());
    test.end(Some(Gap::TimedOut));
    assert!(wait.enter(239).is_none());
    wait.enter(240).unwrap().end(None);
    assert!(wait.enter(240).is_some() && !wait.refusing());
}

#[test]
fn grc2_reads_already_out_do_not_lengthen_the_wait() {
    let wait = GithubWait::default();
    let out: Vec<_> = (0..3).map(|_| wait.enter(0).unwrap()).collect();
    for pass in out {
        pass.end(Some(Gap::Limited(Limit::Unsaid)));
    }
    assert!(wait.enter(120).is_some());
}

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static OTHER: AtomicUsize = AtomicUsize::new(0);

struct Record;

impl log::Log for Record {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        let line = record.args().to_string();
        if line.contains("GitHub") {
            LINES.lock().unwrap().push(line);
        } else {
            OTHER.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn flush(&self) {}
}

#[test]
fn grc3_one_log_line_starts_the_refusals_and_one_ends_them() {
    log::set_logger(&Record).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let gh = gh();
    let fold = fold(&gh);
    ask(&fold, &gh, "a", 0);
    refuse(&gh, 403, "", RECORDED);
    for now in [0, 1, 120, 121] {
        ask(&fold, &gh, "a", now);
    }
    answer(&gh);
    ask(&fold, &gh, "a", 360);
    ask(&fold, &gh, "a", 420);
    assert_eq!(
        *LINES.lock().unwrap(),
        [
            "GitHub is refusing calls; next try at 1970-01-01T00:02:00Z",
            "GitHub answers again",
        ]
    );
}

#[test]
fn grc1_a_refused_first_read_shows_no_pr() {
    let gh = gh();
    refuse(&gh, 429, "", "{}");
    let folded = ask(&fold(&gh), &gh, "a", 0);
    assert!(folded.pull.is_none() && folded.owed);
    assert!(matches!(
        folded.evidence,
        Some(Evidence::Incomplete(Gap::Limited(_)))
    ));
}
