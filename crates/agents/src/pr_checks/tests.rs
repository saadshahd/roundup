use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::github_fold::GithubFold;

pub(crate) const HEAD: &str = "1111111111111111111111111111111111111111";

pub(crate) struct Gh {
    pub(crate) dir: tempfile::TempDir,
}

impl Gh {
    pub(crate) fn new(url: &str, head: &str, runs: &[(&str, &str)], required: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let gh = dir.path().join("gh");
        std::fs::write(
            &gh,
            r#"#!/bin/sh
d=$(dirname "$0")
etag=""; ep=""
while [ $# -gt 0 ]; do
  case "$1" in
  -H) shift; case "$1" in "If-None-Match: "*) etag="${1#If-None-Match: }";; esac ;;
  api|--include) ;;
  *) ep="$1" ;;
  esac
  shift
done
echo "$ep ${etag:+etag}" >> "$d/calls"
[ -f "$d/sleep" ] && sleep 30
[ -f "$d/fail" ] && exit $(cat "$d/fail")
[ -f "$d/refuse" ] && { cat "$d/refuse"; exit 1; }
case "$ep" in
*"/pulls?"*) if [ -f "$d/pull.json" ]; then body="[$(cat "$d/pull.json")]"; else body="[]"; fi ;;
*/pulls/*) if [ -f "$d/pull.json" ]; then body=$(cat "$d/pull.json"); else printf 'HTTP/2.0 404 Not Found\n\n{}'; exit 1; fi ;;
*/check-runs*) body=$(cat "$d/runs.json") ;;
*/status) body=$(cat "$d/status.json") ;;
*/rules/branches/*) body=$(cat "$d/rules.json") ;;
esac
tag="\"$(printf '%s' "$body" | cksum | cut -d' ' -f1)\""
if [ "$etag" = "$tag" ]; then printf 'HTTP/2.0 304 Not Modified\n\n'; echo 'gh: HTTP 304' >&2; exit 1; fi
printf 'HTTP/2.0 200 OK\nEtag: %s\n\n%s' "$tag" "$body"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let this = Self { dir };
        this.pull(url, head, false);
        this.runs(runs);
        this.put("status.json", r#"{"statuses":[]}"#);
        this.required(required);
        this
    }

    pub(crate) fn put(&self, name: &str, body: &str) {
        std::fs::write(self.dir.path().join(name), body).unwrap();
    }

    pub(crate) fn pull(&self, url: &str, head: &str, armed: bool) {
        let number = url.rsplit('/').next().unwrap();
        let auto = if armed {
            r#"{"merge_method":"merge"}"#
        } else {
            "null"
        };
        self.put(
            "pull.json",
            &format!(
                r#"{{"number":{number},"state":"open","draft":false,"html_url":"{url}","head":{{"ref":"work","sha":"{head}"}},"base":{{"ref":"main","sha":"0"}},"auto_merge":{auto},"mergeable":true}}"#
            ),
        );
    }

    pub(crate) fn runs(&self, runs: &[(&str, &str)]) {
        let runs: Vec<String> = runs
            .iter()
            .enumerate()
            .map(|(id, (name, conclusion))| match *conclusion {
                "pending" => format!(
                    r#"{{"id":{id},"name":"{name}","status":"in_progress","conclusion":null}}"#
                ),
                done => format!(
                    r#"{{"id":{id},"name":"{name}","status":"completed","conclusion":"{done}"}}"#
                ),
            })
            .collect();
        self.put(
            "runs.json",
            &format!(r#"{{"check_runs":[{}]}}"#, runs.join(",")),
        );
    }

    pub(crate) fn required(&self, names: &[&str]) {
        let checks: Vec<String> = names
            .iter()
            .map(|name| format!(r#"{{"context":"{name}"}}"#))
            .collect();
        let rules = if names.is_empty() {
            "[]".to_owned()
        } else {
            format!(
                r#"[{{"type":"required_status_checks","parameters":{{"required_status_checks":[{}]}}}}]"#,
                checks.join(",")
            )
        };
        self.put("rules.json", &rules);
    }

    pub(crate) fn gh(&self) -> PathBuf {
        self.dir.path().join("gh")
    }

    pub(crate) fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect()
    }

    fn read(&self) -> Evidence {
        read_with(&self.gh(), self.dir.path(), Duration::from_secs(5))
    }
}

fn read_with(gh: &Path, dir: &Path, timeout: Duration) -> Evidence {
    GithubFold::with_gh(gh.to_owned(), timeout)
        .ask("agent", dir, "work", 1)
        .evidence
        .expect("an ask folds evidence")
}

const URL: &str = "https://github.com/acme/widgets/pull/42";
const PASS: &[(&str, &str)] = &[("check", "success"), ("rules", "success")];
const REQUIRED: &[&str] = &["check", "rules"];

fn gap(evidence: Evidence) -> Gap {
    match evidence {
        Evidence::Incomplete(gap) => gap,
        Evidence::Complete(facts) | Evidence::Pending(facts) => {
            panic!("reported identity: {facts:?}")
        }
    }
}

#[test]
fn nr10_complete_success_binds_identity_and_head() {
    let Evidence::Complete(facts) = Gh::new(URL, HEAD, PASS, REQUIRED).read() else {
        panic!("complete success was not complete");
    };
    assert_eq!(
        (
            facts.host.as_str(),
            facts.repository.as_str(),
            facts.number,
            facts.head.as_str()
        ),
        ("github.com", "acme/widgets", 42, HEAD)
    );
    assert!(facts.passing() && facts.read_at > 0);
    assert_eq!(facts.checks.len(), 2);
}

#[test]
fn nr10_pending_failed_and_empty_are_distinct() {
    let pending = &[("check", "success"), ("rules", "pending")];
    let Evidence::Pending(facts) = Gh::new(URL, HEAD, pending, REQUIRED).read() else {
        panic!("pending checks lost their stable identity");
    };
    assert_eq!(facts.head, HEAD);
    assert!(facts.checks.is_empty());
    let Evidence::Pending(_) = Gh::new(URL, HEAD, &[("check", "success")], REQUIRED).read() else {
        panic!("an unreported required check read as concluded");
    };
    assert_eq!(
        gap(Gh::new(URL, HEAD, PASS, &[]).read()),
        Gap::NoRequiredChecks
    );
    let failed = &[("check", "failure"), ("rules", "success")];
    let Evidence::Complete(facts) = Gh::new(URL, HEAD, failed, REQUIRED).read() else {
        panic!("a concluded failure is complete evidence");
    };
    assert!(!facts.passing());
    assert_eq!(facts.checks[0].conclusion, Conclusion::Failed);
}

#[test]
fn nr10_unknown_bucket_and_bad_json_never_pass() {
    let odd = &[("check", "mystery"), ("rules", "success")];
    assert_eq!(
        gap(Gh::new(URL, HEAD, odd, REQUIRED).read()),
        Gap::ReadFailed
    );
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    gh.put("runs.json", "not json");
    assert_eq!(gap(gh.read()), Gap::ReadFailed);
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    gh.put("fail", "2");
    assert_eq!(gap(gh.read()), Gap::ReadFailed);
}

#[test]
fn nr10_unavailable_gh_is_not_passing() {
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    gh.put("fail", "4");
    assert_eq!(gap(gh.read()), Gap::NotLoggedIn);
    let missing = read_with(
        Path::new("/nonexistent/gh"),
        gh.dir.path(),
        Duration::from_secs(1),
    );
    assert_eq!(gap(missing), Gap::GhMissing);
    let plain = gh.dir.path().join("plain");
    std::fs::write(&plain, "x").unwrap();
    assert_eq!(
        gap(read_with(&plain, gh.dir.path(), Duration::from_secs(1))),
        Gap::Refused
    );
}

#[test]
fn nr10_timeout_is_not_passing() {
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    gh.put("sleep", "");
    let started = std::time::Instant::now();
    let out = read_with(&gh.gh(), gh.dir.path(), Duration::from_millis(300));
    assert_eq!(gap(out), Gap::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn nr10_checks_are_read_for_the_pr_head() {
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    let Evidence::Complete(facts) = gh.read() else {
        panic!("complete");
    };
    assert_eq!(facts.head, HEAD);
    assert!(
        gh.calls()
            .iter()
            .any(|call| call.contains(&format!("/commits/{HEAD}/check-runs")))
    );
}

fn git_in(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn nr10_non_github_remote_is_unavailable() {
    let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
    gh.put("fail", "1");
    git_in(gh.dir.path(), &["init", "-q"]);
    git_in(
        gh.dir.path(),
        &[
            "remote",
            "add",
            "origin",
            "git@gitlab.example.com:acme/widgets.git",
        ],
    );
    assert_eq!(gap(gh.read()), Gap::NonGithubRemote);
}

#[test]
fn z3742o_remote_hosts_keep_their_classification() {
    for (remote, expected) in [
        ("https://github.com/acme/widgets.git", Gap::ReadFailed),
        (
            "https://gitlab.example.com/acme/widgets.git",
            Gap::NonGithubRemote,
        ),
        ("ssh://git@github.com/acme/widgets.git", Gap::ReadFailed),
        (
            "ssh://git@gitlab.example.com/acme/widgets.git",
            Gap::NonGithubRemote,
        ),
        ("git@github.com:acme/widgets.git", Gap::ReadFailed),
        ("ssh://git@github.com:22/acme/widgets.git", Gap::ReadFailed),
        (
            "https://git@github.com:443/acme/widgets.git",
            Gap::ReadFailed,
        ),
        (
            "https://github.com@gitlab.example.com:443/acme/widgets.git",
            Gap::NonGithubRemote,
        ),
        (
            "ssh://git@gitlab.example.com:2222/github.com/widgets.git",
            Gap::NonGithubRemote,
        ),
        ("/tmp/widgets.git", Gap::ReadFailed),
        ("https://", Gap::ReadFailed),
    ] {
        let gh = Gh::new(URL, HEAD, PASS, REQUIRED);
        gh.put("fail", "1");
        git_in(gh.dir.path(), &["init", "-q"]);
        git_in(gh.dir.path(), &["remote", "add", "origin", remote]);
        assert_eq!(gap(gh.read()), expected, "{remote}");
    }
}

#[test]
fn nr10_same_pr_number_in_two_repositories_stays_distinct() {
    let a = Gh::new(
        "https://github.com/acme/widgets/pull/42",
        HEAD,
        PASS,
        REQUIRED,
    )
    .read();
    let b = Gh::new(
        "https://github.com/acme/gadgets/pull/42",
        HEAD,
        PASS,
        REQUIRED,
    )
    .read();
    let (Evidence::Complete(a), Evidence::Complete(b)) = (a, b) else {
        panic!("both complete");
    };
    assert_eq!((a.number, b.number), (42, 42));
    assert_ne!((&a.host, &a.repository), (&b.host, &b.repository));
}
