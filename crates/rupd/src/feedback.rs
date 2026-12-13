//! U7210c to U7210e (`scenarios/send-feedback.md`): the Daemon files the owner's feedback as an
//! Issue with the owner's `gh`, and tells the dialog whether `gh` can.

use contracts::ActorKind;
use contracts::feedback::{Check, Draft, DraftOf, DraftParams, Filed, Gh, SendParams};
use rpc::{RpcError, code};

use crate::github::gh;
use crate::{Conn, Daemon};

const REPO: &str = "saadshahd/roundup";
/// FB11: how many of the newest Daemon log lines a report carries.
const LOG_LINES: usize = 30;
const TITLE_CHARS: usize = 70;

/// U7210c: the first line of `text` that is not blank, trimmed and cut to 70 characters.
fn title(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(
        line.chars()
            .take(TITLE_CHARS)
            .collect::<String>()
            .trim_end()
            .to_owned(),
    )
}

/// FB11: `line` with each home folder (`/Users/<name>`, `/home/<name>`) shown as `~`.
fn without_homes(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = ["/Users/", "/home/"]
        .iter()
        .filter_map(|root| rest.find(root).map(|at| (at, root.len())))
        .min()
    {
        let (start, root) = at;
        out.push_str(rest.get(..start).unwrap_or_default());
        out.push('~');
        let after = rest.get(start + root..).unwrap_or_default();
        rest = after
            .find('/')
            .and_then(|slash| after.get(slash..))
            .unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// FB11: `line` with the home folder as `~` and each token-shaped word masked.
fn redacted(line: &str) -> String {
    let mut mask_next = false;
    without_homes(line)
        .split(' ')
        .map(|word| {
            let secret = mask_next
                || ["ghp_", "gho_", "ghs_", "ghu_", "ghr_", "github_pat_", "sk-"]
                    .iter()
                    .any(|prefix| word.starts_with(prefix))
                || word.contains("token=")
                || word.contains("TOKEN=");
            mask_next = word.eq_ignore_ascii_case("bearer");
            if secret { "[redacted]" } else { word }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// FB11: the last `LOG_LINES` lines of `log`, redacted.
fn log_tail(log: &str) -> Vec<String> {
    let mut tail: Vec<String> = log.lines().rev().take(LOG_LINES).map(redacted).collect();
    tail.reverse();
    tail
}

impl Daemon {
    fn owner_only(conn: &Conn, method: &str) -> Result<(), RpcError> {
        if conn.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden(format!(
                "{method} is the owner's own action"
            )));
        }
        Ok(())
    }

    /// U7210e: the `gh --version` text, or `None` when `gh` cannot run.
    async fn gh_version(&self) -> Option<String> {
        gh(&self.project, &["--version"], None).await.ok()
    }

    pub(crate) async fn check_feedback(&self, conn: &mut Conn) -> Result<Check, RpcError> {
        Self::owner_only(conn, "feedback.check")?;
        let version = self.gh_version().await;
        let state = match &version {
            None => Gh::Missing,
            Some(_) if gh(&self.project, &["auth", "status"], None).await.is_ok() => Gh::Ready,
            Some(_) => Gh::SignedOut,
        };
        Ok(Check {
            gh: state,
            diagnostics: self.diagnostics(),
            herdr_core: self.machine_core.version().await,
        })
    }

    /// FB11: the Rail state and the recent log lines of this Daemon, as Markdown lines. The log names
    /// Agents and Projects by id only (S8888d); redaction covers a path or token that slipped in.
    fn diagnostics(&self) -> String {
        let log = self
            .data_dir
            .ancestors()
            .nth(2)
            .map(|data| data.join(format!("{}.log", crate::daemon_log::LOG_FILE)))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let tail = log_tail(&log).join("\n");
        format!(
            "- Agents running: {}\n\nRecent rupd log:\n```text\n{}\n```\n",
            self.agents.live_agents().len(),
            if tail.is_empty() { "(no lines)" } else { &tail }
        )
    }

    /// AF4: the comment on Issue `number`, or `None` when that Issue has closed since the draft.
    async fn comment_on_issue(&self, number: u64, body: &str) -> Result<Option<Filed>, RpcError> {
        let id = number.to_string();
        let view = gh(
            &self.project,
            &["issue", "view", &id, "--repo", REPO, "--json", "state,url"],
            None,
        )
        .await?;
        let view: serde_json::Value = serde_json::from_str(&view)
            .map_err(|_| RpcError::internal("gh printed no Issue state"))?;
        if view.get("state").and_then(|state| state.as_str()) != Some("OPEN") {
            return Ok(None);
        }
        let url = view
            .get("url")
            .and_then(|url| url.as_str())
            .ok_or_else(|| RpcError::internal("gh printed no Issue URL"))?
            .to_owned();
        gh(
            &self.project,
            &["issue", "comment", &id, "--repo", REPO, "--body-file", "-"],
            Some(body),
        )
        .await?;
        let number =
            u32::try_from(number).map_err(|_| RpcError::internal("Issue number too large"))?;
        Ok(Some(Filed { number, url }))
    }

    pub(crate) async fn save_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftParams,
    ) -> Result<(), RpcError> {
        if conn.actor.kind != ActorKind::Agent {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "feedback.draft names an Agent; only an Agent saves its own draft",
            ));
        }
        let draft = Draft {
            text: p.text,
            issue: p.issue,
        };
        self.agents.save_feedback_draft(&conn.actor.id, draft)
    }

    pub(crate) async fn read_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftOf,
    ) -> Result<Option<Draft>, RpcError> {
        Self::owner_only(conn, "feedback.draftGet")?;
        Ok(self.agents.feedback_draft(&p.agent))
    }

    pub(crate) async fn discard_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftOf,
    ) -> Result<(), RpcError> {
        Self::owner_only(conn, "feedback.draftDiscard")?;
        self.agents.discard_feedback_draft(&p.agent);
        Ok(())
    }

    pub(crate) async fn send_feedback(
        &self,
        conn: &mut Conn,
        p: SendParams,
    ) -> Result<Filed, RpcError> {
        Self::owner_only(conn, "feedback.send")?;
        let title = title(&p.text)
            .ok_or_else(|| RpcError::new(code::INVALID_PARAMS, "text must not be blank"))?;
        let body = format!(
            "## What happened\n{}\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- {}\n{}\n",
            p.text.trim_end(),
            p.versions.trim(),
            p.diagnostics.trim_end(),
        );
        if let Some(number) = p.issue
            && let Some(filed) = self.comment_on_issue(number, &body).await?
        {
            return Ok(filed);
        }
        let args = [
            "issue",
            "create",
            "--repo",
            REPO,
            "--title",
            &title,
            "--body-file",
            "-",
        ];
        let out = gh(&self.project, &args, Some(&body)).await?;
        let url = out
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| line.starts_with("https://"))
            .ok_or_else(|| RpcError::internal("gh printed no Issue URL"))?;
        let number = url
            .rsplit('/')
            .next()
            .and_then(|last| last.parse().ok())
            .ok_or_else(|| RpcError::internal("gh printed an Issue URL without a number"))?;
        Ok(Filed {
            number,
            url: url.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::tests::{FAKE, fake_gh};
    use crate::machines::Core;
    use contracts::Actor;
    use serde_json::{Value, json};

    const VERSIONS: &str = "roundup 1.0 (abc123) · herdr-core 0.1.20 · macOS 26.1";
    const DIAGNOSTICS: &str = "- Agents running: 0\n\nRecent rupd log:\n```text\n(no lines)\n```\n";

    /// The body `feedback.send` files for `text`, with this module's versions and diagnostics.
    fn filed_body(text: &str) -> String {
        format!(
            "## What happened\n{text}\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- {VERSIONS}\n{DIAGNOSTICS}",
        )
    }

    struct Setup {
        bin: tempfile::TempDir,
        _data: tempfile::TempDir,
        daemon: Daemon,
        _project: tempfile::TempDir,
    }

    /// A signed-in `gh` of `version` that files Issue 7300 and keeps the file `--attach` names.
    fn gh_of(version: &str) -> String {
        format!(
            r#"case "$1" in
--version) echo "gh version {version} (2026-11-05)";;
auth) echo "Logged in";;
*) echo https://github.com/o/r/issues/7300;;
esac"#
        )
    }

    /// A Daemon whose `gh` is a fake running `body` and whose herdr-core is missing; the fake's
    /// argv and stdin are read from `bin`.
    fn setup(body: &str) -> Setup {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), body)));
        let mut daemon = Daemon::open_project(project.path(), data.path()).unwrap().0;
        daemon.machine_core = Core::new(|| Box::pin(async { Err(herdr::Error::Missing) }));
        Setup {
            bin,
            _data: data,
            daemon,
            _project: project,
        }
    }

    async fn call_as(
        daemon: &Daemon,
        actor: Actor,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let (events, _) = tokio::sync::mpsc::unbounded_channel();
        let mut conn = Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor,
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        daemon.route(&mut conn, method, params).await
    }

    async fn call(daemon: &Daemon, method: &str, params: Value) -> Value {
        call_as(daemon, Actor::user(), method, params)
            .await
            .unwrap()
    }

    fn send(text: &str) -> Value {
        json!({"text": text, "versions": VERSIONS, "diagnostics": DIAGNOSTICS})
    }

    fn argv(s: &Setup) -> Vec<String> {
        std::fs::read_to_string(s.bin.path().join("gh.argv"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn creates(s: &Setup) -> Vec<String> {
        argv(s)
            .into_iter()
            .filter(|line| line.starts_with("issue create"))
            .collect()
    }

    #[tokio::test]
    async fn u7210c_send_runs_one_issue_create_with_the_work_order_body_on_stdin() {
        let s = setup(&gh_of("2.103.3"));
        let filed = call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
        assert_eq!(
            filed,
            json!({"number": 7300, "url": "https://github.com/o/r/issues/7300"})
        );
        let creates = creates(&s);
        assert_eq!(creates.len(), 1);
        assert_eq!(
            creates[0],
            "issue create --repo saadshahd/roundup --title the Rail jumps --body-file -"
        );
        let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
        assert_eq!(stdin, filed_body("the Rail jumps"));
    }

    #[tokio::test]
    async fn u7210c_the_title_is_the_first_line_cut_to_70_characters() {
        let s = setup(&gh_of("2.103.3"));
        let long = format!("\n  hello  \n{}", "x".repeat(80));
        call(&s.daemon, "feedback.send", send(&long)).await;
        let cut = format!("{}\nsecond", "y".repeat(80));
        call(&s.daemon, "feedback.send", send(&cut)).await;
        let creates = creates(&s);
        assert!(creates[0].contains("--title hello --body-file -"));
        assert!(creates[1].contains(&format!("--title {} --body-file -", "y".repeat(70))));
        let blank = call_as(&s.daemon, Actor::user(), "feedback.send", send(" \n "))
            .await
            .unwrap_err();
        assert_eq!(blank.code, code::INVALID_PARAMS);
        assert_eq!(argv(&s).len(), 2, "a blank text runs no gh");
    }

    #[tokio::test]
    async fn fb11_the_filed_body_holds_the_diagnostics_and_the_log_is_redacted() {
        let s = setup(&gh_of("2.103.3"));
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/x".into());
        let log = format!("t INFO a one\nt INFO b {home}/secret ghp_abc123 Bearer abc.def\n");
        let root = s.daemon.data_dir.ancestors().nth(2).unwrap().to_owned();
        std::fs::write(root.join("rupd.log"), log).unwrap();
        let check = call(&s.daemon, "feedback.check", json!(null)).await;
        let diagnostics = check["diagnostics"].as_str().unwrap();
        assert!(diagnostics.starts_with("- Agents running: 0\n"));
        assert!(
            diagnostics.contains("t INFO a one\nt INFO b ~/secret [redacted] Bearer [redacted]\n")
        );
        assert!(!diagnostics.contains("ghp_abc123") && !diagnostics.contains("abc.def"));
    }

    #[test]
    fn fb11_the_log_tail_keeps_only_the_newest_lines() {
        let log: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let tail = log_tail(&log);
        assert_eq!((tail.len(), tail[0].as_str()), (LOG_LINES, "line 70"));
    }

    #[tokio::test]
    async fn u7210c_a_failure_names_gh_with_its_first_stderr_line() {
        let s = setup(
            r#"case "$1" in --version) echo "gh version 2.103.3";; *) echo 'HTTP 401: Bad credentials' >&2; echo second >&2; exit 1;; esac"#,
        );
        let err = call_as(
            &s.daemon,
            Actor::user(),
            "feedback.send",
            send("the Rail jumps"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "gh: HTTP 401: Bad credentials");
    }

    #[tokio::test]
    async fn u7210c_no_token_variable_is_set_or_read() {
        let s = setup(&format!("env > \"$0.env\"; {}", gh_of("2.103.3")));
        call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
        let env = std::fs::read_to_string(s.bin.path().join("gh.env")).unwrap();
        for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
            let seen = env.lines().any(|l| l.starts_with(&format!("{name}=")));
            assert_eq!(
                seen,
                std::env::var_os(name).is_some(),
                "{name} is the Daemon's own"
            );
        }
        let body = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
        assert!(!body.contains("GH_TOKEN=") && !body.contains("GITHUB_TOKEN="));
    }

    #[tokio::test]
    async fn u7210c_an_agent_is_forbidden() {
        let s = setup(&gh_of("2.103.3"));
        let agent = || Actor {
            kind: ActorKind::Agent,
            id: "a1".into(),
            parent: None,
        };
        for (method, params) in [
            ("feedback.send", send("the Rail jumps")),
            ("feedback.check", json!(null)),
        ] {
            let err = call_as(&s.daemon, agent(), method, params)
                .await
                .unwrap_err();
            assert_eq!(err.code, code::FORBIDDEN);
        }
        assert!(argv(&s).is_empty());
    }

    #[tokio::test]
    async fn u7210e_check_names_a_missing_gh_a_signed_out_gh_and_a_ready_one() {
        let s = setup(&gh_of("2.103.3"));
        let ready = call(&s.daemon, "feedback.check", json!(null)).await;
        assert_eq!(ready["gh"], json!("ready"));
        assert_eq!(argv(&s), ["--version", "auth status"], "no token is read");

        let s = setup(
            r#"case "$1" in --version) echo "gh version 2.102.0";; *) echo 'You are not logged into any GitHub hosts.' >&2; exit 1;; esac"#,
        );
        let out = call(&s.daemon, "feedback.check", json!(null)).await;
        assert_eq!(out["gh"], json!("signed-out"));

        let s = setup("exit 0");
        FAKE.with(|f| *f.borrow_mut() = Some("/nonexistent/gh".into()));
        let missing = call(&s.daemon, "feedback.check", json!(null)).await;
        assert_eq!(missing["gh"], json!("missing"));
    }

    fn agent_actor(id: &str) -> Actor {
        Actor {
            kind: ActorKind::Agent,
            id: id.into(),
            parent: None,
        }
    }

    async fn mode(s: &Setup) -> String {
        let node = call(
            &s.daemon,
            "agent.createMode",
            json!({"name": "reporter", "prompt": "p"}),
        )
        .await;
        node["id"].as_str().unwrap().to_owned()
    }

    async fn drafted(s: &Setup, id: &str) -> bool {
        let tree = call(&s.daemon, "rail.tree", json!(null)).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap()["feedback_draft"]
            .as_bool()
            .unwrap()
    }

    #[tokio::test]
    async fn af1_a_draft_call_saves_one_draft_and_flags_the_rail_node() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        assert!(!drafted(&s, &id).await);
        call_as(
            &s.daemon,
            agent_actor(&id),
            "feedback.draft",
            json!({"text": "terminal_open failed: boom", "issue": 12}),
        )
        .await
        .unwrap();
        assert!(drafted(&s, &id).await);
        let draft = call(&s.daemon, "feedback.draftGet", json!({"agent": id})).await;
        assert_eq!(
            draft,
            json!({"text": "terminal_open failed: boom", "issue": 12})
        );
        assert!(argv(&s).is_empty(), "nothing reaches GitHub before Send");
    }

    #[tokio::test]
    async fn af1_a_second_call_replaces_the_draft() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        for (text, issue) in [("first", Some(3)), ("second", None)] {
            let mut p = json!({"text": text});
            if let Some(issue) = issue {
                p["issue"] = json!(issue);
            }
            call_as(&s.daemon, agent_actor(&id), "feedback.draft", p)
                .await
                .unwrap();
        }
        let draft = call(&s.daemon, "feedback.draftGet", json!({"agent": id})).await;
        assert_eq!(draft, json!({"text": "second"}));
    }

    #[tokio::test]
    async fn af1_a_blank_text_is_invalid() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        let err = call_as(
            &s.daemon,
            agent_actor(&id),
            "feedback.draft",
            json!({"text": " \n "}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(!drafted(&s, &id).await);
        let from_user = call_as(
            &s.daemon,
            Actor::user(),
            "feedback.draft",
            json!({"text": "x"}),
        )
        .await
        .unwrap_err();
        assert_eq!(from_user.code, code::INVALID_PARAMS);
    }

    #[tokio::test]
    async fn af1_an_agent_is_forbidden_feedback_send() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        let err = call_as(
            &s.daemon,
            agent_actor(&id),
            "feedback.send",
            send("the Rail jumps"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN);
        assert!(argv(&s).is_empty());
    }

    #[tokio::test]
    async fn af2_a_draft_raises_no_dialog_toast_or_notification() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        let tree_before = call(&s.daemon, "rail.tree", json!(null)).await;
        let messages_before = call(&s.daemon, "message.list", json!({})).await;
        call_as(
            &s.daemon,
            agent_actor(&id),
            "feedback.draft",
            json!({"text": "boom"}),
        )
        .await
        .unwrap();
        let mut tree_after = call(&s.daemon, "rail.tree", json!(null)).await;
        for node in tree_after.as_array_mut().unwrap() {
            if node["id"] == id {
                assert_eq!(node["feedback_draft"], json!(true));
                node["feedback_draft"] = json!(false);
            }
        }
        assert_eq!(tree_after, tree_before, "only the flag moves");
        assert_eq!(
            call(&s.daemon, "message.list", json!({})).await,
            messages_before,
            "no Door Message"
        );
    }

    #[tokio::test]
    async fn af2_removing_the_agent_removes_its_draft() {
        let s = setup(&gh_of("2.103.3"));
        let id = mode(&s).await;
        call_as(
            &s.daemon,
            agent_actor(&id),
            "feedback.draft",
            json!({"text": "boom"}),
        )
        .await
        .unwrap();
        call(&s.daemon, "rail.remove", json!({"id": id})).await;
        let draft = call(&s.daemon, "feedback.draftGet", json!({"agent": id})).await;
        assert_eq!(draft, json!(null));
        call(&s.daemon, "feedback.draftDiscard", json!({"agent": id})).await;
    }

    /// A signed-in `gh` whose `issue view` says the Issue is `state`.
    fn gh_viewing(state: &str) -> String {
        format!(
            r#"case "$1 $2" in
"--version ") echo "gh version 2.103.3";;
"issue view") echo '{{"state":"{state}","url":"https://github.com/o/r/issues/12"}}';;
*) echo https://github.com/o/r/issues/7300;;
esac"#
        )
    }

    fn comments(s: &Setup) -> Vec<String> {
        argv(s)
            .into_iter()
            .filter(|line| line.starts_with("issue comment"))
            .collect()
    }

    fn send_to(issue: u64) -> Value {
        let mut p = send("terminal_open failed");
        p["issue"] = json!(issue);
        p
    }

    #[tokio::test]
    async fn af4_send_with_an_issue_runs_one_issue_comment() {
        let s = setup(&gh_viewing("OPEN"));
        let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
        assert_eq!(
            filed,
            json!({"number": 12, "url": "https://github.com/o/r/issues/12"})
        );
        assert_eq!(
            comments(&s),
            ["issue comment 12 --repo saadshahd/roundup --body-file -"]
        );
        assert!(creates(&s).is_empty());
        let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
        assert_eq!(stdin, filed_body("terminal_open failed"));
    }

    #[tokio::test]
    async fn af4_a_closed_issue_files_a_new_one() {
        let s = setup(&gh_viewing("CLOSED"));
        let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
        assert_eq!(filed["number"], 7300);
        assert!(comments(&s).is_empty());
        assert_eq!(creates(&s).len(), 1);
    }

    #[tokio::test]
    async fn af4_send_without_an_issue_runs_one_issue_create() {
        let s = setup(&gh_viewing("OPEN"));
        call(&s.daemon, "feedback.send", send("terminal_open failed")).await;
        assert_eq!(creates(&s).len(), 1);
        assert!(comments(&s).is_empty());
        assert_eq!(argv(&s).len(), 1, "no Issue is read without a number");
    }
}
