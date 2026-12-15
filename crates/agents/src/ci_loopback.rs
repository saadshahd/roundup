use std::collections::BTreeMap;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::github_fold::{Asker, get};
pub use crate::pr_checks::Gap;
use crate::pr_checks::{self, Pull};

pub const CAP: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub name: String,
    pub conclusion: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Green,
    Failed(Vec<Failed>),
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
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    details_url: Option<String>,
}

#[derive(Deserialize)]
struct Statuses {
    statuses: Vec<Status>,
}

#[derive(Deserialize)]
struct Status {
    context: String,
    state: String,
    #[serde(default)]
    target_url: Option<String>,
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

enum Report {
    Pending,
    Passed,
    Ignored,
    Failed(Failed),
}

fn reports(runs: &[u8], statuses: &[u8]) -> Option<BTreeMap<String, Report>> {
    let runs: Runs = serde_json::from_slice(runs).ok()?;
    let statuses: Statuses = serde_json::from_slice(statuses).ok()?;
    let mut latest: BTreeMap<String, Run> = BTreeMap::new();
    for run in runs.check_runs {
        if latest.get(&run.name).is_none_or(|kept| kept.id < run.id) {
            latest.insert(run.name.clone(), run);
        }
    }
    let mut out: BTreeMap<String, Report> = latest
        .into_values()
        .map(|run| {
            let report = match (run.status.as_str(), run.conclusion.as_deref()) {
                ("completed", Some("success")) => Report::Passed,
                ("completed", Some("cancelled" | "skipped" | "neutral")) => Report::Ignored,
                ("completed", Some(conclusion)) => Report::Failed(Failed {
                    name: run.name.clone(),
                    conclusion: conclusion.to_owned(),
                    url: run.html_url.or(run.details_url).unwrap_or_default(),
                }),
                _ => Report::Pending,
            };
            (run.name, report)
        })
        .collect();
    for status in statuses.statuses {
        let report = match status.state.as_str() {
            "success" => Report::Passed,
            "failure" | "error" => Report::Failed(Failed {
                name: status.context.clone(),
                conclusion: status.state,
                url: status.target_url.unwrap_or_default(),
            }),
            _ => Report::Pending,
        };
        out.insert(status.context, report);
    }
    Some(out)
}

pub fn outcome(runs: &[u8], statuses: &[u8], rules: &[u8]) -> Option<Outcome> {
    let rules: Vec<Rule> = serde_json::from_slice(rules).ok()?;
    let required: Vec<String> = rules
        .into_iter()
        .filter(|rule| rule.kind == "required_status_checks")
        .flat_map(|rule| rule.parameters.map(|p| p.required_status_checks))
        .flatten()
        .map(|check| check.context)
        .collect();
    let mut reports = reports(runs, statuses)?;
    let names = if required.is_empty() {
        reports.keys().cloned().collect()
    } else {
        required
    };
    if names.is_empty() {
        return Some(Outcome::Pending);
    }
    let mut pending = false;
    let mut failed = Vec::new();
    for name in names {
        match reports.remove(&name) {
            None | Some(Report::Pending) => pending = true,
            Some(Report::Failed(check)) => failed.push(check),
            Some(Report::Passed | Report::Ignored) => {}
        }
    }
    Some(if pending {
        Outcome::Pending
    } else if failed.is_empty() {
        Outcome::Green
    } else {
        Outcome::Failed(failed)
    })
}

pub fn note(number: u64, head: &str, failed: &[Failed]) -> String {
    let short: String = head.chars().take(7).collect();
    let mut text = format!("PR #{number} at {short}: required checks failed.");
    for check in failed {
        text.push_str(&format!(
            "\n- {}: {} {}",
            check.name, check.conclusion, check.url
        ));
    }
    text
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempts {
    heads: Vec<String>,
    capped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Route,
    Cap(Vec<String>),
    Quiet,
}

impl Attempts {
    pub fn failing(&mut self, head: &str) -> Step {
        if self.capped || self.heads.iter().any(|seen| seen == head) {
            return Step::Quiet;
        }
        self.heads.push(head.to_owned());
        if self.heads.len() >= CAP {
            self.capped = true;
            return Step::Cap(self.heads.clone());
        }
        Step::Route
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn capped(&self) -> bool {
        self.capped
    }
}

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub head: String,
    pub draft: bool,
    pub dirty: bool,
    pub behind: bool,
    pub pending: bool,
    pub outcome: Option<Outcome>,
}

#[derive(Default)]
pub struct PrReader {
    etags: Mutex<HashMap<String, (String, Vec<u8>)>>,
}

impl PrReader {
    pub fn read(&self, gh: &Path, dir: &Path, number: u64) -> Result<Option<Read>, Gap> {
        let gh = gh.to_owned();
        let asker: Asker = Arc::new(move |dir, endpoint, etag| {
            pr_checks::ask(&gh, dir, endpoint, etag, Instant::now() + TIMEOUT)
        });
        let mut etags = self.etags.lock().unwrap_or_else(|e| e.into_inner());
        let mut fetch = |endpoint: String, missing: &[u8]| -> Result<Vec<u8>, Gap> {
            get(&asker, dir, &mut etags, &endpoint)
                .map(|body| body.unwrap_or_else(|| missing.to_vec()))
        };
        let pull = fetch(format!("repos/{{owner}}/{{repo}}/pulls/{number}"), b"")?;
        let Ok(pull) = serde_json::from_slice::<Pull>(&pull) else {
            return Ok(None);
        };
        if pull.state != "open" {
            return Ok(None);
        }
        let state = pull.mergeable_state.as_deref().unwrap_or_default();
        let (dirty, behind) = (state == "dirty", state == "behind");
        let draft = pull.draft == Some(true);
        let outcome = if draft {
            None
        } else {
            let sha = &pull.head.sha;
            let runs = fetch(
                format!("repos/{{owner}}/{{repo}}/commits/{sha}/check-runs?per_page=100"),
                br#"{"check_runs":[]}"#,
            )?;
            let statuses = fetch(
                format!("repos/{{owner}}/{{repo}}/commits/{sha}/status"),
                br#"{"statuses":[]}"#,
            )?;
            let rules = fetch(
                format!("repos/{{owner}}/{{repo}}/rules/branches/{}", pull.base.name),
                b"[]",
            )?;
            outcome(&runs, &statuses, &rules)
        };
        Ok(Some(Read {
            head: pull.head.sha.clone(),
            draft,
            dirty,
            behind,
            pending: pull.armed() || outcome == Some(Outcome::Pending),
            outcome,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(items: &[(u64, &str, &str, &str)]) -> Vec<u8> {
        let items: Vec<String> = items
            .iter()
            .map(|(id, name, status, conclusion)| {
                let conclusion = if conclusion.is_empty() {
                    "null".to_owned()
                } else {
                    format!("\"{conclusion}\"")
                };
                format!(
                    "{{\"id\":{id},\"name\":\"{name}\",\"status\":\"{status}\",\"conclusion\":{conclusion},\"html_url\":\"https://x/{name}/{id}\"}}"
                )
            })
            .collect();
        format!("{{\"check_runs\":[{}]}}", items.join(",")).into_bytes()
    }

    const NONE: &[u8] = br#"{"statuses":[]}"#;
    const RULES: &[u8] = br#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"a"},{"context":"b"}]}}]"#;

    #[test]
    fn a10240c_a_failure_waits_for_the_running_required_check_then_sends_one_batched_note() {
        let waiting = runs(&[
            (1, "a", "completed", "failure"),
            (2, "b", "in_progress", ""),
        ]);
        assert_eq!(outcome(&waiting, NONE, RULES), Some(Outcome::Pending));
        let done = runs(&[
            (1, "a", "completed", "failure"),
            (2, "b", "completed", "timed_out"),
        ]);
        let Some(Outcome::Failed(failed)) = outcome(&done, NONE, RULES) else {
            panic!("expected failure");
        };
        assert_eq!(failed.len(), 2);
    }

    #[test]
    fn a10240c_the_note_names_sha_every_check_conclusion_and_url() {
        let done = runs(&[
            (1, "a", "completed", "failure"),
            (2, "b", "completed", "timed_out"),
        ]);
        let Some(Outcome::Failed(failed)) = outcome(&done, NONE, RULES) else {
            panic!("expected failure");
        };
        let text = note(7, "0123456789abcdef", &failed);
        assert!(text.contains("PR #7 at 0123456:"), "{text}");
        assert!(text.contains("- a: failure https://x/a/1"), "{text}");
        assert!(text.contains("- b: timed_out https://x/b/2"), "{text}");
    }

    #[test]
    fn a10240c_an_optional_check_failure_is_ignored() {
        let done = runs(&[
            (1, "a", "completed", "success"),
            (2, "b", "completed", "success"),
            (3, "lint", "completed", "failure"),
        ]);
        assert_eq!(outcome(&done, NONE, RULES), Some(Outcome::Green));
    }

    #[test]
    fn a10240c_no_branch_rules_falls_back_to_all_checks() {
        let done = runs(&[
            (1, "a", "completed", "success"),
            (3, "lint", "completed", "failure"),
        ]);
        let Some(Outcome::Failed(failed)) = outcome(&done, NONE, b"[]") else {
            panic!("expected failure");
        };
        assert_eq!(failed[0].name, "lint");
    }

    #[test]
    fn a10240c_commit_statuses_count_with_their_target_url() {
        let statuses =
            br#"{"statuses":[{"context":"ci","state":"failure","target_url":"https://ci/1"}]}"#;
        let Some(Outcome::Failed(failed)) = outcome(&runs(&[]), statuses, b"[]") else {
            panic!("expected failure");
        };
        assert_eq!(failed[0].url, "https://ci/1");
    }

    #[test]
    fn a10240d_a_cancelled_old_run_burns_no_attempt() {
        let done = runs(&[
            (1, "a", "completed", "cancelled"),
            (2, "b", "completed", "skipped"),
        ]);
        assert_eq!(outcome(&done, NONE, RULES), Some(Outcome::Green));
    }

    #[test]
    fn a10240d_a_repeat_read_of_one_head_burns_none() {
        let mut attempts = Attempts::default();
        assert_eq!(attempts.failing("h1"), Step::Route);
        assert_eq!(attempts.failing("h1"), Step::Quiet);
        assert_eq!(attempts.failing("h2"), Step::Route);
    }

    #[test]
    fn a10240d_three_failing_heads_stop_routing_mark_the_row_and_escalate_once() {
        let mut attempts = Attempts::default();
        attempts.failing("h1");
        attempts.failing("h2");
        assert_eq!(
            attempts.failing("h3"),
            Step::Cap(vec!["h1".into(), "h2".into(), "h3".into()])
        );
        assert!(attempts.capped());
        assert_eq!(attempts.failing("h4"), Step::Quiet);
    }

    #[test]
    fn a10240e_a_green_pass_resets_the_count() {
        let mut attempts = Attempts::default();
        for head in ["h1", "h2", "h3"] {
            attempts.failing(head);
        }
        attempts.reset();
        assert!(!attempts.capped());
        assert_eq!(attempts.failing("h4"), Step::Route);
    }
}
