//! Required-check evidence for a PR, read through the user's own `gh api` (NR10, WF8928g).
//! Pending checks retain a stable current PR identity; only `Evidence::Complete` carries checks.
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use serde::Deserialize;
use wait_timeout::ChildExt;

const LIMIT: u64 = 1024 * 1024;

/// Why a read is not complete evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    GhMissing,
    Refused,
    NotLoggedIn,
    ReadFailed,
    TimedOut,
    NoRequiredChecks,
    NonGithubRemote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conclusion {
    Passed,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub conclusion: Conclusion,
}

/// One stable PR read; only complete evidence carries the concluded checks bound to `head`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrChecks {
    pub host: String,
    /// `owner/name`, so two repositories sharing a PR number never mix.
    pub repository: String,
    pub number: u64,
    /// `gh`'s `isDraft`; `None` when it gave none.
    pub draft: Option<bool>,
    pub head: String,
    pub checks: Vec<Check>,
    /// Seconds since the Unix epoch when the facts were read.
    pub read_at: u64,
}

impl PrChecks {
    /// Differs whenever the repository, PR, head or check set does.
    pub fn revision(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (&self.host, &self.repository, self.number, &self.head).hash(&mut hasher);
        for check in &self.checks {
            (&check.name, check.conclusion as u8).hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }

    /// True only when every required check passed or was skipped.
    #[cfg(test)]
    pub fn passing(&self) -> bool {
        self.checks
            .iter()
            .all(|c| matches!(c.conclusion, Conclusion::Passed | Conclusion::Skipped))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    Complete(PrChecks),
    /// Identity was stable across the check read, but pending checks cannot authorize a match.
    Pending(PrChecks),
    Incomplete(Gap),
}

/// One answer of a conditional `gh api` read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// `200`: the body, and the ETag to ask with next time.
    Fresh {
        etag: Option<String>,
        body: Vec<u8>,
    },
    /// `304`: what was read with the ETag still holds.
    Same,
    /// `404`: GitHub has no such thing.
    Missing,
    Failed(Gap),
}

/// WF8928g: reads `endpoint` with `gh api` in `dir`, sending `etag` as `If-None-Match`.
pub(crate) fn ask(
    gh: &Path,
    dir: &Path,
    endpoint: &str,
    etag: Option<&str>,
    deadline: Instant,
) -> Answer {
    let condition = etag.map(|etag| format!("If-None-Match: {etag}"));
    let mut args = vec!["api", "--include"];
    if let Some(condition) = &condition {
        args.extend(["-H", condition]);
    }
    args.push(endpoint);
    let out = match run(gh, dir, &args, deadline) {
        Ok(out) => out,
        Err(gap) => return Answer::Failed(gap),
    };
    let text = String::from_utf8_lossy(&out.bytes);
    let (status, etag, body) = split_response(&text);
    match (status, out.code) {
        (Some(200), 0) => Answer::Fresh {
            etag,
            body: body.as_bytes().to_vec(),
        },
        (Some(304), _) => Answer::Same,
        (Some(404), _) => Answer::Missing,
        (_, 4) => Answer::Failed(Gap::NotLoggedIn),
        // gh exits 1 with no answer when no remote points at a GitHub host.
        (None, 1) if non_github_remote(dir) => Answer::Failed(Gap::NonGithubRemote),
        _ => Answer::Failed(Gap::ReadFailed),
    }
}

/// `gh api --include` output: the status code, the ETag header and the body after the blank line.
pub fn split_response(text: &str) -> (Option<u16>, Option<String>, &str) {
    let (head, body) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .unwrap_or((text, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .filter(|line| line.starts_with("HTTP/"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok());
    let etag = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("etag")
            .then(|| value.trim().to_owned())
    });
    (status, etag, body)
}

/// The fields of a pull request `gh api` returns that the fold keeps.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct Pull {
    pub(crate) number: u64,
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) draft: Option<bool>,
    pub(crate) html_url: String,
    pub(crate) head: Side,
    pub(crate) base: Side,
    #[serde(default)]
    pub(crate) auto_merge: Option<serde_json::Value>,
    #[serde(default)]
    pub(crate) mergeable: Option<bool>,
    #[serde(default)]
    pub(crate) mergeable_state: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct Side {
    #[serde(rename = "ref")]
    pub(crate) name: String,
    pub(crate) sha: String,
}

impl Pull {
    pub(crate) fn armed(&self) -> bool {
        self.auto_merge
            .as_ref()
            .is_some_and(|value| !value.is_null())
    }
}

#[derive(Deserialize)]
struct Runs {
    check_runs: Vec<Run>,
}
#[derive(Deserialize)]
struct Run {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
}
#[derive(Deserialize)]
struct Statuses {
    statuses: Vec<Status>,
}
#[derive(Deserialize)]
struct Status {
    context: String,
    state: String,
}
#[derive(Deserialize)]
struct Rule {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    parameters: Option<RuleParameters>,
}
#[derive(Deserialize)]
struct RuleParameters {
    #[serde(default)]
    required_status_checks: Vec<RuleCheck>,
}
#[derive(Deserialize)]
struct RuleCheck {
    context: String,
}

/// A check's bucket as `gh pr checks` names it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bucket {
    Pass,
    Fail,
    Skipping,
    Cancel,
    Pending,
}

/// The latest check run per name and every commit status, each as its bucket; `None` for a
/// state no bucket names.
fn buckets(runs: &[u8], statuses: &[u8]) -> Result<Vec<(String, Option<Bucket>)>, Gap> {
    let runs: Runs = serde_json::from_slice(runs).map_err(|_| Gap::ReadFailed)?;
    let statuses: Statuses = serde_json::from_slice(statuses).map_err(|_| Gap::ReadFailed)?;
    let mut latest: BTreeMap<String, Run> = BTreeMap::new();
    for run in runs.check_runs {
        if latest.get(&run.name).is_none_or(|kept| kept.id < run.id) {
            latest.insert(run.name.clone(), run);
        }
    }
    let mut buckets: Vec<(String, Option<Bucket>)> = latest
        .into_values()
        .map(|run| {
            let bucket = match (run.status.as_str(), run.conclusion.as_deref()) {
                ("completed", Some("success")) => Some(Bucket::Pass),
                (
                    "completed",
                    Some("failure" | "timed_out" | "action_required" | "startup_failure" | "stale"),
                ) => Some(Bucket::Fail),
                ("completed", Some("skipped" | "neutral")) => Some(Bucket::Skipping),
                ("completed", Some("cancelled")) => Some(Bucket::Cancel),
                ("queued" | "in_progress" | "waiting" | "requested" | "pending", _) => {
                    Some(Bucket::Pending)
                }
                _ => None,
            };
            (run.name, bucket)
        })
        .collect();
    buckets.extend(statuses.statuses.into_iter().map(|status| {
        let bucket = match status.state.as_str() {
            "success" => Some(Bucket::Pass),
            "failure" | "error" => Some(Bucket::Fail),
            "pending" => Some(Bucket::Pending),
            _ => None,
        };
        (status.context, bucket)
    }));
    Ok(buckets)
}

/// The CI mark of a pull request: `conflicts` when GitHub says it cannot merge, else from every
/// check run and commit status of its head.
pub(crate) fn ci(pull: &Pull, runs: &[u8], statuses: &[u8]) -> Result<&'static str, Gap> {
    if pull.mergeable == Some(false) {
        return Ok("conflicts");
    }
    let buckets = buckets(runs, statuses)?;
    let any = |want: Bucket| buckets.iter().any(|(_, bucket)| *bucket == Some(want));
    Ok(if buckets.is_empty() {
        "no-ci"
    } else if any(Bucket::Pending) {
        "running"
    } else if any(Bucket::Fail) || any(Bucket::Cancel) {
        "failed"
    } else if buckets.iter().any(|(_, bucket)| bucket.is_none()) {
        "unknown"
    } else {
        "passed"
    })
}

/// NR10: the required checks of `pull`'s head, from its check runs, commit statuses and the
/// rules of its Base, read at `read_at`. A required check no run or status reports yet is pending.
pub(crate) fn evidence(
    pull: &Pull,
    runs: &[u8],
    statuses: &[u8],
    rules: &[u8],
    read_at: u64,
) -> Evidence {
    match required(pull, runs, statuses, rules, read_at) {
        Ok(evidence) => evidence,
        Err(gap) => Evidence::Incomplete(gap),
    }
}

fn required(
    pull: &Pull,
    runs: &[u8],
    statuses: &[u8],
    rules: &[u8],
    read_at: u64,
) -> Result<Evidence, Gap> {
    let (host, repository) = identity(&pull.html_url, pull.number).ok_or(Gap::ReadFailed)?;
    if pull.head.sha.is_empty() {
        return Err(Gap::ReadFailed);
    }
    let rules: Vec<Rule> = serde_json::from_slice(rules).map_err(|_| Gap::ReadFailed)?;
    let names: BTreeSet<String> = rules
        .into_iter()
        .filter(|rule| rule.kind == "required_status_checks")
        .flat_map(|rule| {
            rule.parameters
                .map(|p| p.required_status_checks)
                .unwrap_or_default()
        })
        .map(|check| check.context)
        .collect();
    if names.is_empty() {
        return Err(Gap::NoRequiredChecks);
    }
    let buckets = buckets(runs, statuses)?;
    let mut checks = Vec::new();
    let mut pending = false;
    for name in names {
        let conclusion = match buckets.iter().find(|(each, _)| *each == name) {
            None | Some((_, Some(Bucket::Pending))) => {
                pending = true;
                continue;
            }
            Some((_, None)) => return Err(Gap::ReadFailed),
            Some((_, Some(Bucket::Pass))) => Conclusion::Passed,
            Some((_, Some(Bucket::Fail))) => Conclusion::Failed,
            Some((_, Some(Bucket::Skipping))) => Conclusion::Skipped,
            Some((_, Some(Bucket::Cancel))) => Conclusion::Cancelled,
        };
        checks.push(Check { name, conclusion });
    }
    let facts = PrChecks {
        host,
        repository,
        number: pull.number,
        draft: pull.draft,
        head: pull.head.sha.clone(),
        checks: if pending { Vec::new() } else { checks },
        read_at,
    };
    Ok(if pending {
        Evidence::Pending(facts)
    } else {
        Evidence::Complete(facts)
    })
}

/// `https://host/owner/repo/pull/N` -> (host, owner/repo), only when N is the PR number.
fn identity(url: &str, number: u64) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let mut parts = rest.split('/');
    let host = parts.next().filter(|h| !h.is_empty())?;
    let (owner, name) = (parts.next()?, parts.next()?);
    (parts.next()? == "pull" && parts.next()?.parse() == Ok(number)).then_some(())?;
    if owner.is_empty() || name.is_empty() {
        return None;
    }
    Some((host.to_ascii_lowercase(), format!("{owner}/{name}")))
}

fn non_github_remote(dir: &Path) -> bool {
    let Ok(out) = rpc::busy::output(
        rpc::busy::command("git")
            .current_dir(dir)
            .args(["remote", "get-url", "origin"])
            .stderr(Stdio::null()),
    ) else {
        return false;
    };
    let remote = String::from_utf8_lossy(&out.stdout);
    let remote = remote.trim();
    let parsed = url::Url::parse(remote);
    let host = if remote.contains("://") {
        parsed.as_ref().ok().and_then(url::Url::host_str)
    } else {
        // url rejects SCP syntax; retain its classification (Z3742o capability record on #3742).
        remote
            .split_once('@')
            .map(|(_, rest)| rest.split(':').next().unwrap_or(""))
            .map(|h| h.rsplit('@').next().unwrap_or(h))
    };
    out.status.success() && host.is_some_and(|h| !h.is_empty() && h != "github.com")
}

struct Output {
    code: i32,
    bytes: Vec<u8>,
}

fn run(gh: &Path, dir: &Path, args: &[&str], deadline: Instant) -> Result<Output, Gap> {
    let mut command = rpc::busy::command(gh);
    command
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1")
        .process_group(0);
    rpc::busy::counted(&mut command, |command| wait_for(command, deadline))
}

fn wait_for(command: &mut Command, deadline: Instant) -> Result<Output, Gap> {
    let mut child = command.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => Gap::GhMissing,
        std::io::ErrorKind::PermissionDenied => Gap::Refused,
        _ => Gap::ReadFailed,
    })?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Gap::ReadFailed);
    };
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(LIMIT + 1).read_to_end(&mut bytes);
        bytes
    });
    let status = child
        .wait_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()
        .flatten();
    if let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        // Descendants holding the pipe die with the group, so the reader always ends.
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
    let bytes = reader.join().unwrap_or_default();
    let Some(status) = status else {
        return Err(Gap::TimedOut);
    };
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > LIMIT {
        return Err(Gap::ReadFailed);
    }
    // A signalled gh has no code: unavailable, never passing.
    Ok(Output {
        code: status.code().unwrap_or(-1),
        bytes,
    })
}

#[cfg(test)]
pub(crate) mod tests;
