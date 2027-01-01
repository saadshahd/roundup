use contracts::ActorKind;
use contracts::github::{
    BranchParams, BranchRules, Issue, Number, Pr, PrCreateParams, PrCreated, SetBodyParams, State,
};
use rpc::{RpcError, code};
use serde::Deserialize;
use serde_json::Value;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

use crate::{Conn, Daemon, github_token};

const LINE_MAX: usize = 200;
const PR_FIELDS: &str = "number,url,title,body,state,isDraft,autoMergeRequest,headRefOid,mergedAt";
const ISSUE_FIELDS: &str = "number,url,title,body,state,labels,stateReason";

fn number(value: i32) -> Result<String, RpcError> {
    if value < 1 {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "number must be a positive integer",
        ));
    }
    Ok(value.to_string())
}

pub(crate) fn pr_alias(method: &str, mut params: Value) -> Result<Value, RpcError> {
    if !matches!(
        method,
        "github.prGet" | "github.prSetBody" | "github.prReady" | "github.prAutoMerge"
    ) {
        return Ok(params);
    }
    let Some(map) = params.as_object_mut() else {
        return Ok(params);
    };
    let alias = map.remove("pr");
    if map.contains_key("number") {
        return Ok(params);
    }
    let parsed = match alias {
        None => {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "number is required: it is the PR's number, a positive integer",
            ));
        }
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        Some(_) => None,
    };
    match parsed.filter(|n| (1..=i64::from(i32::MAX)).contains(n)) {
        Some(n) => {
            map.insert("number".into(), Value::from(n));
            Ok(params)
        }
        None => Err(RpcError::new(
            code::INVALID_PARAMS,
            "pr must be a positive integer",
        )),
    }
}

fn whose_number(err: RpcError, kind: &str, number: &str) -> RpcError {
    if err.code != code::NOT_FOUND {
        return err;
    }
    RpcError::not_found(format!(
        "{}; no {kind} {number} exists in this Project's repository (the number is GitHub's, not an Agent's id)",
        err.message
    ))
}

fn first_line(stderr: &str) -> String {
    first_line_hiding(stderr, secret_values())
}

#[expect(
    clippy::disallowed_methods,
    reason = "scrubs every live secret-looking variable from gh's stderr, whichever the Daemon inherited"
)]
fn secret_values() -> Vec<String> {
    std::env::vars()
        .filter(|(name, value)| {
            let name = name.to_ascii_uppercase();
            value.len() >= 4
                && ["TOKEN", "SECRET", "KEY", "PASSWORD", "AUTH"]
                    .iter()
                    .any(|word| name.contains(word))
        })
        .map(|(_, value)| value)
        .collect()
}

fn first_line_hiding(stderr: &str, secrets: Vec<String>) -> String {
    let mut line = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("no message")
        .to_string();
    for secret in secrets {
        line = line.replace(&secret, "***");
    }
    if line.to_ascii_lowercase().contains("authorization") {
        line = "a header was reported".into();
    }
    let mut end = line.len().min(LINE_MAX);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line.truncate(end);
    line
}

pub(crate) async fn gh(
    dir: &std::path::Path,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<String, RpcError> {
    run(&program(), dir, args, stdin).await
}

pub(crate) async fn gh_as(
    token: &str,
    dir: &std::path::Path,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<String, RpcError> {
    run_with(&program(), dir, args, stdin, Some(token)).await
}

pub(crate) fn program() -> std::ffi::OsString {
    #[cfg(test)]
    if let Some(fake) = tests::FAKE.with(|fake| fake.borrow().clone()) {
        return fake.into();
    }
    "gh".into()
}

pub(crate) async fn run_paused(
    program: &std::ffi::OsStr,
    dir: &std::path::Path,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<String, RpcError> {
    agents::keychain::wait_while_paused().await;
    run(program, dir, args, stdin).await
}

pub(crate) async fn run(
    program: &std::ffi::OsStr,
    dir: &std::path::Path,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<String, RpcError> {
    run_with(program, dir, args, stdin, None).await
}

async fn run_with(
    program: &std::ffi::OsStr,
    dir: &std::path::Path,
    args: &[&str],
    stdin: Option<&str>,
    token: Option<&str>,
) -> Result<String, RpcError> {
    let mut command = rpc::busy::async_command(program);
    if let Some(token) = token {
        command.env("GH_TOKEN", token);
    }
    let mut child = command
        .args(args)
        .current_dir(dir)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            RpcError::internal(format!(
                "gh could not run: {}",
                first_line(&err.to_string())
            ))
        })?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes()).await;
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| RpcError::internal("gh did not answer within 60 s"))?
        .map_err(|err| {
            RpcError::internal(format!("gh failed: {}", first_line(&err.to_string())))
        })?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let line = first_line(&String::from_utf8_lossy(&out.stderr));
    let lower = line.to_ascii_lowercase();
    if lower.contains("could not resolve to") || lower.contains("no pull requests found") {
        return Err(RpcError::not_found(format!("gh: {line}")));
    }
    Err(RpcError::internal(format!("gh: {line}")))
}

fn parse<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, RpcError> {
    serde_json::from_str(text).map_err(|_| {
        RpcError::internal(format!(
            "gh printed output that is not JSON: {}",
            first_line(text)
        ))
    })
}

fn state(raw: &str) -> Result<State, RpcError> {
    match raw.to_ascii_uppercase().as_str() {
        "OPEN" => Ok(State::Open),
        "CLOSED" => Ok(State::Closed),
        "MERGED" => Ok(State::Merged),
        other => Err(RpcError::internal(format!(
            "gh reported the state {other:?}"
        ))),
    }
}

#[derive(Deserialize)]
struct RawPr {
    number: u32,
    url: String,
    title: String,
    #[serde(default)]
    body: String,
    state: String,
    #[serde(rename = "isDraft", default)]
    is_draft: bool,
    #[serde(rename = "autoMergeRequest", default)]
    auto_merge: Option<Value>,
    #[serde(rename = "headRefOid", default)]
    head: String,
    #[serde(rename = "mergedAt", default)]
    merged_at: Option<String>,
}

#[derive(Deserialize)]
struct RawLabel {
    name: String,
}

#[derive(Deserialize)]
struct RawIssue {
    number: u32,
    url: String,
    title: String,
    #[serde(default)]
    body: String,
    state: String,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(rename = "stateReason", default)]
    state_reason: Option<String>,
}

#[derive(Deserialize)]
struct RawRule {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    parameters: RawRuleParameters,
}

#[derive(Deserialize, Default)]
struct RawRuleParameters {
    #[serde(default)]
    allowed_merge_methods: Vec<String>,
    #[serde(default)]
    required_status_checks: Vec<RawCheck>,
}

#[derive(Deserialize)]
struct RawCheck {
    context: String,
}

impl Daemon {
    pub(crate) async fn pr_now(&self, number: &str) -> Result<Pr, RpcError> {
        let raw: RawPr = parse(
            &gh(
                &self.project,
                &["pr", "view", number, "--json", PR_FIELDS],
                None,
            )
            .await
            .map_err(|err| whose_number(err, "PR", number))?,
        )?;
        Ok(Pr {
            number: raw.number,
            url: raw.url,
            title: raw.title,
            body: raw.body,
            state: state(&raw.state)?,
            draft: raw.is_draft,
            auto_merge: raw.auto_merge.is_some_and(|value| !value.is_null()),
            head: raw.head,
            merged_at: raw.merged_at.filter(|at| !at.is_empty()),
        })
    }

    async fn issue_now(&self, number: &str) -> Result<Issue, RpcError> {
        let raw: RawIssue = parse(
            &gh(
                &self.project,
                &["issue", "view", number, "--json", ISSUE_FIELDS],
                None,
            )
            .await
            .map_err(|err| whose_number(err, "Issue", number))?,
        )?;
        Ok(Issue {
            number: raw.number,
            url: raw.url,
            title: raw.title,
            body: raw.body,
            state: state(&raw.state)?,
            labels: raw.labels.into_iter().map(|label| label.name).collect(),
            state_reason: raw.state_reason.filter(|reason| !reason.is_empty()),
        })
    }

    async fn github_caller(&self, conn: &Conn) -> Result<(), RpcError> {
        if conn.actor.kind == ActorKind::Agent {
            self.require_door(&conn.actor).await?;
        }
        Ok(())
    }

    pub(crate) async fn github_pr_get(&self, conn: &mut Conn, p: Number) -> Result<Pr, RpcError> {
        self.github_caller(conn).await?;
        self.pr_now(&number(p.number)?).await
    }

    pub(crate) async fn github_issue_get(
        &self,
        conn: &mut Conn,
        p: Number,
    ) -> Result<Issue, RpcError> {
        self.github_caller(conn).await?;
        self.issue_now(&number(p.number)?).await
    }

    pub(crate) async fn github_pr_set_body(
        &self,
        conn: &mut Conn,
        p: SetBodyParams,
    ) -> Result<Pr, RpcError> {
        self.github_caller(conn).await?;
        let n = number(p.number)?;
        if p.body.is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "body must not be empty",
            ));
        }
        gh(
            &self.project,
            &["pr", "edit", &n, "--body-file", "-"],
            Some(&p.body),
        )
        .await
        .map_err(|err| whose_number(err, "PR", &n))?;
        self.pr_now(&n).await
    }

    pub(crate) async fn github_pr_ready(&self, conn: &mut Conn, p: Number) -> Result<Pr, RpcError> {
        self.github_caller(conn).await?;
        let pr = self.change_pr(&number(p.number)?, true).await?;
        self.watch_pr(conn, &pr).await;
        Ok(pr)
    }

    pub(crate) async fn github_pr_auto_merge(
        &self,
        conn: &mut Conn,
        p: Number,
    ) -> Result<Pr, RpcError> {
        self.github_caller(conn).await?;
        let pr = self.change_pr(&number(p.number)?, false).await?;
        self.watch_pr(conn, &pr).await;
        Ok(pr)
    }

    async fn watch_pr(&self, conn: &Conn, pr: &Pr) {
        if conn.actor.kind != ActorKind::Agent || pr.state != State::Open {
            return;
        }
        let parent = match self.rail().await {
            Ok(nodes) => nodes
                .iter()
                .find(|node| node.id == conn.actor.id)
                .and_then(|node| node.parent.clone()),
            Err(_) => None,
        };
        let door = match parent {
            Some(parent) if self.agents.is_door(&parent).await => Some(parent),
            _ => None,
        };
        self.pr_watches.watching(pr.number, &conn.actor.id, door);
    }

    pub(crate) async fn github_pr_create(
        &self,
        conn: &mut Conn,
        p: PrCreateParams,
    ) -> Result<PrCreated, RpcError> {
        self.github_caller(conn).await?;
        for (name, value) in [("head", &p.head), ("base", &p.base), ("title", &p.title)] {
            if value.trim().is_empty() {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!("{name} must not be empty"),
                ));
            }
        }
        let token = self.pr_token(conn).await?;
        let (labels, missing_labels) = match (&token, p.labels.is_empty()) {
            (_, true) => (Vec::new(), Vec::new()),
            _ => self.split_labels(token.as_deref(), p.labels).await?,
        };
        let mut args = vec![
            "pr",
            "create",
            "--head",
            &p.head,
            "--base",
            &p.base,
            "--title",
            &p.title,
            "--body-file",
            "-",
        ];
        for label in &labels {
            args.extend(["--label", label]);
        }
        let printed = match &token {
            Some(token) => gh_as(token, &self.project, &args, Some(&p.body))
                .await
                .map_err(|err| github_token::hide(err, token))?,
            None => gh(&self.project, &args, Some(&p.body)).await?,
        };
        let n = printed
            .lines()
            .rev()
            .find_map(|line| {
                line.trim()
                    .rsplit('/')
                    .next()
                    .filter(|n| n.parse::<u32>().is_ok())
            })
            .ok_or_else(|| {
                RpcError::internal(format!(
                    "gh printed no PR address: {}",
                    first_line(&printed)
                ))
            })?
            .to_owned();
        let pr = self.pr_now(&n).await?;
        self.watch_pr(conn, &pr).await;
        Ok(PrCreated { pr, missing_labels })
    }

    pub(crate) async fn github_branch_rules(
        &self,
        conn: &mut Conn,
        p: BranchParams,
    ) -> Result<BranchRules, RpcError> {
        self.github_caller(conn).await?;
        if p.branch.trim().is_empty() || p.branch.contains(['?', '#']) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "branch is not a branch name",
            ));
        }
        let path = format!("repos/{{owner}}/{{repo}}/rules/branches/{}", p.branch);
        let rows: Vec<RawRule> = parse(&gh(&self.project, &["api", &path], None).await?)?;
        let mut rules = BranchRules {
            requires_pr: false,
            required_checks: Vec::new(),
            merge_methods: Vec::new(),
        };
        for row in rows {
            match row.kind.as_str() {
                "pull_request" => {
                    rules.requires_pr = true;
                    rules.merge_methods = row.parameters.allowed_merge_methods;
                }
                "required_status_checks" => rules.required_checks.extend(
                    row.parameters
                        .required_status_checks
                        .into_iter()
                        .map(|check| check.context),
                ),
                _ => {}
            }
        }
        Ok(rules)
    }

    async fn change_pr(&self, n: &str, ready: bool) -> Result<Pr, RpcError> {
        let before = self.pr_now(n).await?;
        if before.state != State::Open {
            return Err(RpcError::conflict(format!(
                "PR {n} is {:?}, so it cannot be changed",
                before.state
            )));
        }
        if (ready && !before.draft) || (!ready && before.auto_merge) {
            return Ok(before);
        }
        let args: &[&str] = if ready {
            &["pr", "ready", n]
        } else {
            &["pr", "merge", n, "--auto", "--merge"]
        };
        gh(&self.project, args, None)
            .await
            .map_err(|err| whose_number(err, "PR", n))?;
        self.pr_now(n).await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    thread_local! {
        pub(crate) static FAKE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    }

    const PR_JSON: &str = r#"{"number":7,"url":"https://github.com/o/r/pull/7","title":"T","body":"B","state":"OPEN","isDraft":true,"autoMergeRequest":null,"headRefOid":"abc","mergedAt":null}"#;

    fn daemon_with_gh(view: &str) -> (tempfile::TempDir, tempfile::TempDir, Daemon) {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(
            bin.path(),
            &format!("[ \"$2\" = view ] && echo '{view}'; exit 0"),
        );
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let daemon = crate::tests::daemon_in(project.path());
        (bin, project, daemon)
    }

    async fn call(daemon: &Daemon, method: &str, params: Value) -> Result<Value, RpcError> {
        let (events, _) = tokio::sync::mpsc::unbounded_channel();
        let mut conn = Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: contracts::Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        daemon.route(&mut conn, method, params).await
    }

    fn argv(bin: &tempfile::TempDir) -> String {
        std::fs::read_to_string(bin.path().join("gh.argv")).unwrap_or_default()
    }

    #[tokio::test]
    async fn a5168i_pr_as_a_string_runs_the_same_view_as_number() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        call(&daemon, "github.prGet", json!({"pr": "7"}))
            .await
            .unwrap();
        assert!(argv(&bin).starts_with("pr view 7 --json"));
    }

    #[tokio::test]
    async fn a5168i_pr_as_an_integer_runs_auto_merge_once() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        call(&daemon, "github.prAutoMerge", json!({"pr": 7}))
            .await
            .unwrap();
        assert_eq!(argv(&bin).matches("pr merge 7 --auto --merge").count(), 1);
    }

    #[tokio::test]
    async fn a5168i_number_wins_over_pr() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        call(&daemon, "github.prGet", json!({"number": 7, "pr": 9}))
            .await
            .unwrap();
        assert!(argv(&bin).starts_with("pr view 7 --json"));
    }

    #[tokio::test]
    async fn a5168i_a_bad_pr_runs_no_gh() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        for bad in [json!("x"), json!(0), json!(-3), json!(1.5)] {
            let err = call(&daemon, "github.prGet", json!({"pr": bad}))
                .await
                .unwrap_err();
            assert_eq!(err.code, code::INVALID_PARAMS);
        }
        assert_eq!(argv(&bin), "");
    }

    #[tokio::test]
    async fn a5168i_neither_field_names_number() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        let err = call(&daemon, "github.prReady", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains("number") && err.message.contains("PR's number"));
        assert_eq!(argv(&bin), "");
    }

    #[tokio::test]
    async fn a5168a_pr_get_runs_one_view_and_parses_every_field() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        let pr = call(&daemon, "github.prGet", json!({"number": 7}))
            .await
            .unwrap();
        assert_eq!(pr["state"], "open");
        assert_eq!(pr["draft"], true);
        assert_eq!(pr["autoMerge"], false);
        assert_eq!(pr["head"], "abc");
        assert_eq!(pr["mergedAt"], Value::Null);
        assert_eq!(argv(&bin).lines().count(), 1);
        assert!(argv(&bin).starts_with("pr view 7 --json"));
    }

    #[tokio::test]
    async fn a5168a_issue_get_parses_labels_and_state_reason() {
        let json = r#"{"number":3,"url":"u","title":"T","body":"B","state":"CLOSED","labels":[{"name":"wontfix"}],"stateReason":"NOT_PLANNED"}"#;
        let (_bin, _project, daemon) = daemon_with_gh(json);
        let issue = call(&daemon, "github.issueGet", json!({"number": 3}))
            .await
            .unwrap();
        assert_eq!(issue["state"], "closed");
        assert_eq!(issue["labels"], json!(["wontfix"]));
        assert_eq!(issue["stateReason"], "NOT_PLANNED");
    }

    #[tokio::test]
    async fn a5168b_set_body_sends_the_body_on_stdin_and_returns_the_new_state() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        let pr = call(
            &daemon,
            "github.prSetBody",
            json!({"number": 7, "body": "new $(x) body"}),
        )
        .await
        .unwrap();
        assert_eq!(pr["number"], 7);
        assert!(argv(&bin).starts_with("pr edit 7 --body-file -"));
        assert!(argv(&bin).contains("pr view 7"));
    }

    #[tokio::test]
    async fn a5168b_an_empty_body_runs_no_gh() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        let err = call(
            &daemon,
            "github.prSetBody",
            json!({"number": 7, "body": ""}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert_eq!(argv(&bin), "");
    }

    #[tokio::test]
    async fn a5168b_ready_and_auto_merge_run_their_one_command() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        call(&daemon, "github.prReady", json!({"number": 7}))
            .await
            .unwrap();
        call(&daemon, "github.prAutoMerge", json!({"number": 7}))
            .await
            .unwrap();
        let lines = argv(&bin);
        assert_eq!(lines.matches("pr ready 7").count(), 1);
        assert_eq!(lines.matches("pr merge 7 --auto --merge").count(), 1);
    }

    #[tokio::test]
    async fn a10171a_a_create_ready_or_auto_merge_saves_one_watch() {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(
            bin.path(),
            &format!(
                "[ \"$2\" = create ] && echo https://github.com/o/r/pull/7; [ \"$2\" = view ] && echo '{PR_JSON}'; exit 0"
            ),
        );
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let daemon = crate::tests::daemon_in(project.path());
        let door = call(&daemon, "rail.createWorkstream", json!({"name": "Ship"}))
            .await
            .unwrap();
        let door = door["id"].as_str().unwrap().to_owned();
        let (events, _) = tokio::sync::mpsc::unbounded_channel();
        let mut conn = Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: contracts::Actor {
                kind: ActorKind::Agent,
                id: door.clone(),
                parent: None,
            },
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        for (method, params) in [
            (
                "github.prCreate",
                json!({"head": "b", "base": "main", "title": "T", "body": "B"}),
            ),
            ("github.prReady", json!({"number": 7})),
            ("github.prAutoMerge", json!({"number": 7})),
        ] {
            daemon.route(&mut conn, method, params).await.unwrap();
        }
        let watches = daemon.pr_watches.all();
        assert_eq!(watches.len(), 1);
        assert_eq!(watches[0].number, 7);
        assert_eq!(watches[0].owner.as_deref(), Some(door.as_str()));
    }

    #[tokio::test]
    async fn a5168b_a_repeat_runs_no_write() {
        let json = PR_JSON
            .replace("\"isDraft\":true", "\"isDraft\":false")
            .replace(
                "\"autoMergeRequest\":null",
                "\"autoMergeRequest\":{\"mergeMethod\":\"MERGE\"}",
            );
        let (bin, _project, daemon) = daemon_with_gh(&json);
        call(&daemon, "github.prReady", json!({"number": 7}))
            .await
            .unwrap();
        let pr = call(&daemon, "github.prAutoMerge", json!({"number": 7}))
            .await
            .unwrap();
        assert_eq!(pr["autoMerge"], true);
        assert!(!argv(&bin).contains("pr ready"));
        assert!(!argv(&bin).contains("pr merge"));
    }

    #[tokio::test]
    async fn a5168b_a_closed_pr_is_a_conflict_and_runs_no_write() {
        let (bin, _project, daemon) = daemon_with_gh(&PR_JSON.replace("OPEN", "MERGED"));
        for method in ["github.prReady", "github.prAutoMerge"] {
            let err = call(&daemon, method, json!({"number": 7}))
                .await
                .unwrap_err();
            assert_eq!(err.code, code::CONFLICT);
        }
        assert!(!argv(&bin).contains("pr ready"));
        assert!(!argv(&bin).contains("pr merge"));
    }

    pub(crate) fn fake_gh(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
        let script = dir.join("gh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" >> \"$0.argv\"\npwd > \"$0.cwd\"\ncat > \"$0.stdin\" < /dev/stdin\n{body}\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[tokio::test]
    async fn kc12244d_a_user_call_runs_while_locked() {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(bin.path(), "echo ok");
        agents::keychain::stand_in(true);
        let out = gh_with(&fake, project.path()).await.unwrap();
        assert_eq!(out.trim(), "ok");
        assert!(argv(&bin).contains("version"));
    }

    async fn gh_with(fake: &std::path::Path, dir: &std::path::Path) -> Result<String, RpcError> {
        run(fake.as_os_str(), dir, &["version"], None).await
    }

    #[tokio::test]
    async fn kc12244a_a_paused_run_starts_no_gh_until_the_unlock() {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(bin.path(), "echo ok");
        let state = agents::keychain::stand_in(true);
        let dir = project.path().to_owned();
        let mut task =
            tokio::spawn(
                async move { run_paused(fake.as_os_str(), &dir, &["version"], None).await },
            );
        let early = tokio::time::timeout(std::time::Duration::from_millis(1500), &mut task).await;
        assert!(early.is_err());
        assert_eq!(argv(&bin), "");
        state.set_locked(false);
        assert_eq!(task.await.unwrap().unwrap().trim(), "ok");
    }

    #[tokio::test]
    async fn a5168d_gh_runs_in_the_project_folder_with_the_daemons_environment() {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(bin.path(), "echo '{}'");
        run(
            fake.as_ref(),
            project.path(),
            &["pr", "edit", "7", "--body-file", "-"],
            Some("hello"),
        )
        .await
        .unwrap();
        let read = |name: &str| std::fs::read_to_string(bin.path().join(name)).unwrap();
        assert_eq!(read("gh.argv").trim(), "pr edit 7 --body-file -");
        assert_eq!(read("gh.stdin"), "hello");
        let cwd = std::fs::canonicalize(project.path()).unwrap();
        assert_eq!(read("gh.cwd").trim(), cwd.to_str().unwrap());
    }

    #[tokio::test]
    async fn a5168c_a_non_zero_exit_returns_the_first_stderr_line() {
        let bin = tempfile::tempdir().unwrap();
        let fake = fake_gh(
            bin.path(),
            "echo 'gh: not logged in' >&2; echo second >&2; exit 1",
        );
        let err = run(fake.as_ref(), bin.path(), &["pr", "view", "1"], None)
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INTERNAL);
        assert_eq!(err.message, "gh: gh: not logged in");
    }

    #[tokio::test]
    async fn a5168c_a_missing_gh_names_gh() {
        let empty = tempfile::tempdir().unwrap();
        let absent = empty.path().join("gh");
        let err = run(absent.as_ref(), empty.path(), &["pr", "view", "1"], None)
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INTERNAL);
        assert!(
            err.message.starts_with("gh could not run"),
            "{}",
            err.message
        );
    }

    #[tokio::test]
    async fn a5168c_garbage_output_is_an_error_not_a_panic() {
        let Err(err) = parse::<RawPr>("<html>") else {
            panic!("garbage parsed");
        };
        assert_eq!(err.code, code::INTERNAL);
        assert!(err.message.contains("gh"));
    }

    #[test]
    fn a5168c_the_error_holds_no_environment_value() {
        let line = first_line_hiding(
            &format!("bad credentials ghp_secretvalue123 {}", "x".repeat(300)),
            vec!["ghp_secretvalue123".into()],
        );
        assert!(!line.contains("ghp_secretvalue123"));
        assert!(line.len() <= LINE_MAX);
    }

    #[tokio::test]
    async fn a5168a_a_second_call_runs_gh_again_and_shows_the_new_body() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        call(&daemon, "github.prGet", json!({"number": 7}))
            .await
            .unwrap();
        let fake = fake_gh(
            bin.path(),
            &format!(
                "echo '{}'",
                PR_JSON.replace("\"body\":\"B\"", "\"body\":\"edited\"")
            ),
        );
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let pr = call(&daemon, "github.prGet", json!({"number": 7}))
            .await
            .unwrap();
        assert_eq!(pr["body"], "edited");
        assert_eq!(argv(&bin).lines().count(), 2);
    }

    #[tokio::test]
    async fn a5168a_a_missing_number_is_not_found() {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(
            bin.path(),
            "echo 'Could not resolve to a PullRequest with the number of 9.' >&2; exit 1",
        );
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let daemon = crate::tests::daemon_in(project.path());
        let err = call(&daemon, "github.prGet", json!({"number": 9}))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::NOT_FOUND);
    }

    async fn missing(method: &str) -> (RpcError, String) {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let fake = fake_gh(
            bin.path(),
            "echo 'Could not resolve to a PullRequest with the number of 1218.' >&2; exit 1",
        );
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let daemon = crate::tests::daemon_in(project.path());
        let err = call(&daemon, method, json!({"number": 1218, "body": "b"}))
            .await
            .unwrap_err();
        (err, argv(&bin))
    }

    #[tokio::test]
    async fn a5168j_a_missing_pr_says_the_number_is_githubs_not_an_agent_id() {
        for method in [
            "github.prGet",
            "github.prReady",
            "github.prAutoMerge",
            "github.prSetBody",
        ] {
            let (err, argv) = missing(method).await;
            assert_eq!(err.code, code::NOT_FOUND, "{method}");
            assert!(err.message.contains("Could not resolve"), "{method}");
            assert!(err.message.contains("no PR 1218 exists"), "{method}");
            assert!(err.message.contains("not an Agent's id"), "{method}");
            assert_eq!(argv.lines().count(), 1, "{method}");
        }
    }

    #[tokio::test]
    async fn a5168j_a_missing_issue_says_the_same() {
        let (err, argv) = missing("github.issueGet").await;
        assert_eq!(err.code, code::NOT_FOUND);
        assert!(err.message.contains("no Issue 1218 exists"));
        assert!(err.message.contains("not an Agent's id"));
        assert_eq!(argv.lines().count(), 1);
    }

    #[allow(clippy::disallowed_methods)]
    #[tokio::test]
    async fn a5168d_no_token_variable_is_set_or_read() {
        let (bin, _project, daemon) = daemon_with_gh(PR_JSON);
        let fake = fake_gh(bin.path(), &format!("env > \"$0.env\"; echo '{PR_JSON}'"));
        FAKE.with(|f| *f.borrow_mut() = Some(fake));
        let before: std::collections::BTreeSet<String> =
            std::env::vars().map(|(k, v)| format!("{k}={v}")).collect();
        call(&daemon, "github.prGet", json!({"number": 7}))
            .await
            .unwrap();
        let seen = std::fs::read_to_string(bin.path().join("gh.env")).unwrap();
        for line in seen.lines().filter(|l| l.contains('=')) {
            let key = line.split('=').next().unwrap();
            if key == "GH_TOKEN" || key == "GITHUB_TOKEN" {
                assert!(before.contains(line), "daemon added {key}");
            }
        }
    }

    #[test]
    fn a5168a_a_bad_number_runs_no_gh() {
        for bad in [0, -3] {
            assert_eq!(number(bad).unwrap_err().code, code::INVALID_PARAMS);
        }
        assert_eq!(number(5).unwrap(), "5");
    }
}
