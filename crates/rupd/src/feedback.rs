//! U7210c to U7210e (`scenarios/send-feedback.md`): the Daemon files the owner's feedback as an
//! Issue with the owner's `gh`, and tells the dialog whether `gh` can.

use contracts::ActorKind;
use contracts::feedback::{
    Check, Draft, DraftId, DraftMerge, DraftParams, Drafted, DraftsOf, Failed, Filed, Gh,
    SendParams,
};
use rpc::{RpcError, code};

use crate::github::gh;
use crate::{Conn, Daemon};

const REPO: &str = "saadshahd/roundup";
const LOG_LINES: usize = 30;
const TITLE_CHARS: usize = 70;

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
    pub(crate) fn record_failed_call(
        &self,
        agent: &str,
        method: &str,
        failure: &RpcError,
        input: String,
    ) {
        match self
            .agents
            .record_failed_call_now(agent, method, failure, &input)
        {
            Ok(true) => {}
            Ok(false) => {
                let agents = std::sync::Arc::clone(&self.agents);
                let (agent, method, failure) =
                    (agent.to_owned(), method.to_owned(), failure.clone());
                tokio::task::spawn_blocking(move || {
                    if let Err(err) = agents.record_failed_call(&agent, &method, &failure, &input) {
                        log::warn!("rupd: feedback: failed call not recorded: {err}");
                    }
                });
            }
            Err(err) => log::warn!("rupd: feedback: failed call not recorded: {err}"),
        }
    }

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

    fn agent_only(conn: &Conn, method: &str) -> Result<(), RpcError> {
        if conn.actor.kind != ActorKind::Agent {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{method} names an Agent; only an Agent calls it"),
            ));
        }
        Ok(())
    }

    pub(crate) async fn save_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftParams,
    ) -> Result<Drafted, RpcError> {
        Self::agent_only(conn, "feedback.draft")?;
        self.agents.save_feedback_draft(&conn.actor.id, p)
    }

    pub(crate) async fn record_pending_calls(
        &self,
        conn: &mut Conn,
        p: Failed,
    ) -> Result<(), RpcError> {
        Self::agent_only(conn, "feedback.failed")?;
        self.agents.record_pending_calls(&p.calls)
    }

    pub(crate) async fn read_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftId,
    ) -> Result<Option<Draft>, RpcError> {
        Self::owner_only(conn, "feedback.draftGet")?;
        self.agents.feedback_draft(&p.draft)
    }

    pub(crate) async fn list_feedback_drafts(
        &self,
        conn: &mut Conn,
        p: DraftsOf,
    ) -> Result<Vec<Draft>, RpcError> {
        Self::owner_only(conn, "feedback.drafts")?;
        self.agents.feedback_drafts(p.agent.as_deref())
    }

    pub(crate) async fn discard_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftId,
    ) -> Result<(), RpcError> {
        Self::owner_only(conn, "feedback.draftDiscard")?;
        self.agents.discard_feedback_draft(&p.draft)
    }

    pub(crate) async fn drop_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftId,
    ) -> Result<(), RpcError> {
        Self::owner_only(conn, "feedback.draftDrop")?;
        self.agents.drop_feedback_draft(&p.draft)
    }

    pub(crate) async fn restore_feedback_draft(
        &self,
        conn: &mut Conn,
        p: DraftId,
    ) -> Result<(), RpcError> {
        Self::owner_only(conn, "feedback.draftRestore")?;
        self.agents.restore_feedback_draft(&p.draft)
    }

    pub(crate) async fn merge_feedback_drafts(
        &self,
        conn: &mut Conn,
        p: DraftMerge,
    ) -> Result<Draft, RpcError> {
        Self::owner_only(conn, "feedback.draftMerge")?;
        self.agents.merge_feedback_drafts(&p.drafts)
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
#[path = "feedback_tests.rs"]
mod tests;
