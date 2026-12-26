use contracts::ActorKind;
use contracts::agent::{InstructionDelivery, Instructions, RailNode};
use contracts::deliverable::{PublishedTarget, Resolution, UnavailableCause};
use contracts::message::*;
use messages::Messages;
use rpc::{Module, RpcError};
use serde_json::{Value, json};

use crate::{Conn, Daemon};

fn unknown(cause: impl Into<String>) -> ResultObservation {
    ResultObservation::Unknown {
        cause: cause.into(),
        action:
            "Inspect the exact published result and authoritative source; for an uncertain effect, have the user select a read-only receipt source and retry resolution"
                .into(),
    }
}

impl Daemon {
    pub(crate) async fn result_instructions(
        &self,
        conn: &Conn,
        p: &ProgressParams,
    ) -> Result<Instructions, RpcError> {
        if !self.names_project(&p.project) {
            return Err(RpcError::forbidden("result belongs to another Project"));
        }
        let value = self
            .agents
            .call(
                &self.ctx(conn.actor.clone()),
                "agent.instructions",
                json!({"id":p.id}),
            )
            .await;
        let value = match value {
            Err(error) => return Err(self.agent_not_message(&p.id, error).await),
            Ok(value) => value,
        };
        serde_json::from_value(value).map_err(RpcError::internal)
    }

    pub(crate) fn default_project(&self, method: &str, params: &mut Value) {
        const OWN_PROJECT: [&str; 13] = [
            "message.report",
            "message.progress",
            "message.reconcileWork",
            "message.acceptResult",
            "message.resolveResult",
            "message.resumeWork",
            "message.verifyResult",
            "deliverable.get",
            "deliverable.move",
            "deliverable.remove",
            "deliverable.resolve",
            "pad.restore",
            "pad.redoDelete",
        ];
        let Some(fields) = params
            .as_object_mut()
            .filter(|_| OWN_PROJECT.contains(&method))
        else {
            return;
        };
        let named = fields.get("project").and_then(Value::as_str).unwrap_or("");
        let own = named.is_empty() || (!self.names_project(named) && self.names_worktree(named));
        let pad = method.starts_with("pad.");
        if own || (pad && self.names_project(named)) {
            let id = match pad {
                true => self
                    .publications
                    .project()
                    .unwrap_or_else(|_| self.project_key.clone()),
                false => self.project_key.clone(),
            };
            fields.insert("project".into(), json!(id));
        }
    }

    fn names_worktree(&self, text: &str) -> bool {
        let folder = std::path::Path::new(text);
        self.rail.tree().is_ok_and(|nodes| {
            nodes
                .iter()
                .filter_map(|node| node.worktree())
                .any(|worktree| std::path::Path::new(&worktree.path) == folder)
        })
    }

    pub(crate) fn names_project(&self, text: &str) -> bool {
        text == self.project_key || text == self.project.to_string_lossy()
    }

    pub(crate) async fn agent_not_message(&self, text: &str, error: RpcError) -> RpcError {
        if error.code != rpc::code::NOT_FOUND {
            return error;
        }
        let Some(message) = text
            .parse::<u32>()
            .ok()
            .and_then(|id| self.holder().ok()?.find(id).ok()?)
        else {
            return error;
        };
        let agent = match self.rail().await {
            Ok(nodes) => nodes.into_iter().find(|n| n.id == message.to),
            Err(_) => None,
        };
        let hint = match agent {
            Some(node) => format!("use the Agent `{}`, or `me`", node.name),
            None => "use an Agent name or `me`".into(),
        };
        RpcError::new(
            rpc::code::INVALID_PARAMS,
            format!("`{text}` is a Message, but `id` takes an Agent; {hint}"),
        )
    }

    pub(crate) async fn reported_output(
        &self,
        conn: &Conn,
        p: &mut ReportParams,
    ) -> Result<Option<contracts::deliverable::Deliverable>, RpcError> {
        let Some(output) = p.output.as_mut() else {
            return Ok(None);
        };
        if output.project.is_empty() || self.names_project(&output.project) {
            output.project = self.publications.project()?;
        }
        self.read_deliverable(conn, output.clone())
            .map(Some)
            .map_err(|error| {
                let foreign = matches!(error.data, Some(contracts::RpcErrorData::OtherProject));
                if error.code == rpc::code::NOT_FOUND && !foreign {
                    RpcError::new(
                        rpc::code::INVALID_PARAMS,
                        "output must be a Deliverable id from deliverable_publish; a Pad is not one: publish its revision, then report that id",
                    )
                } else {
                    error
                }
            })
    }

    async fn result_availability(
        &self,
        conn: &Conn,
        report: &ResultReport,
    ) -> Result<Resolution, RpcError> {
        let Some(output) = report.request.output.clone() else {
            return Ok(Resolution::Unavailable {
                cause: UnavailableCause::MissingRevision,
            });
        };
        let read = self.resolve_deliverable(conn, output);
        match read {
            Ok(resolution) => Ok(resolution),
            Err(error) if error.code == rpc::code::NOT_FOUND => Ok(Resolution::Unavailable {
                cause: UnavailableCause::MissingRevision,
            }),
            Err(error) if error.code == rpc::code::FORBIDDEN => Ok(Resolution::Unavailable {
                cause: UnavailableCause::AccessRevoked,
            }),
            Err(error) => Err(error),
        }
    }

    pub(super) fn holder(&self) -> Result<&Messages, RpcError> {
        self.sender
            .get()
            .map(|messages| &**messages)
            .ok_or_else(|| RpcError::internal("Message holder is unavailable"))
    }

    pub(crate) async fn message_progress(
        &self,
        conn: &mut Conn,
        p: ProgressParams,
    ) -> Result<Progress, RpcError> {
        self.result_progress(conn, self.holder()?, &p).await
    }

    pub(crate) async fn message_report(
        &self,
        conn: &mut Conn,
        p: ReportParams,
    ) -> Result<ResultReport, RpcError> {
        let messages = self.holder()?;
        let (report, fresh) = self.result_report(conn, messages, p).await?;
        if fresh {
            self.check_on_arrival(conn, &report);
        }
        Ok(report)
    }

    fn check_on_arrival(&self, conn: &Conn, report: &ResultReport) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let conn = conn.clone();
        let id = ResultId {
            project: report.request.project.clone(),
            id: report.request.id.clone(),
            report: report.report.clone(),
        };
        tokio::spawn(async move {
            let Ok(messages) = me.holder() else { return };
            if let Err(error) = me.result_verify(&conn, messages, id).await {
                log::warn!("report check failed: {}", error.message);
            }
        });
    }

    pub(crate) async fn message_accept_result(
        &self,
        conn: &mut Conn,
        p: AcceptResultParams,
    ) -> Result<ResultAcceptance, RpcError> {
        self.result_accept(conn, self.holder()?, p).await
    }

    pub(crate) async fn message_resolve_result(
        &self,
        conn: &mut Conn,
        p: ResolveResultParams,
    ) -> Result<ResultObservation, RpcError> {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        self.result_resolve(conn, self.holder()?, p, now).await
    }

    pub(crate) async fn message_verify_result(
        &self,
        conn: &mut Conn,
        p: ResultId,
    ) -> Result<ResultObservation, RpcError> {
        self.result_verify(conn, self.holder()?, p).await
    }

    fn unresolved_reports<'a>(
        messages: &Messages,
        reports: &'a [ResultReport],
    ) -> Result<Vec<&'a ResultReport>, RpcError> {
        let mut unresolved = Vec::new();
        for report in reports {
            if report.request.state == ResultState::UnknownEffect
                && !messages
                    .result_observations(&report.report)?
                    .iter()
                    .any(|o| matches!(o, ResultObservation::Resolved { .. }))
            {
                unresolved.push(report);
            }
        }
        Ok(unresolved)
    }

    pub(super) async fn result_progress(
        &self,
        conn: &Conn,
        messages: &Messages,
        p: &ProgressParams,
    ) -> Result<Progress, RpcError> {
        let instructions = self.result_instructions(conn, p).await?;
        let reports = messages.result_reports(&p.id)?;
        let unresolved = Self::unresolved_reports(messages, &reports)?;
        let continued = messages.continuation_messages(&p.id)?;
        let substantive = instructions
            .revisions
            .iter()
            .rposition(|r| {
                !matches!(&r.instruction, contracts::agent::Instruction::Message { message, .. } if continued.contains(message))
            })
            .unwrap_or(0);
        let present = self.rail().await?.iter().any(|n| n.id == p.id);
        let mut results = Vec::new();
        for (index, report) in reports.iter().enumerate() {
            let pending = unresolved.iter().any(|r| r.report == report.report);
            let blocked = unresolved
                .iter()
                .any(|r| r.request.target.id == report.request.target.id);
            let current = pending
                || (!blocked
                    && present
                    && instructions.current == report.order_revision
                    && instructions
                        .revisions
                        .iter()
                        .position(|r| r.revision == report.instruction.revision)
                        .is_some_and(|at| at >= substantive)
                    && !reports
                        .iter()
                        .skip(index + 1)
                        .any(|later| later.request.target.id == report.request.target.id));
            results.push(ResultProgress {
                report: report.clone(),
                current,
                acceptances: messages.result_acceptances(&report.report)?,
                observations: messages.result_observations(&report.report)?,
                availability: self.result_availability(conn, report).await?,
            });
        }
        Ok(Progress {
            instructions,
            results,
        })
    }

    fn check_reporter(&self, conn: &Conn, p: &ReportParams) -> Result<(), RpcError> {
        let peer = conn.peer.and_then(|pid| self.agents.agent_of_peer(pid));
        if conn.actor.kind != ActorKind::Agent
            || peer.as_deref() != Some(&p.id)
            || conn.actor.id != p.id
        {
            return Err(RpcError::forbidden(
                "only the authenticated Agent may report its own Attempt",
            ));
        }
        Ok(())
    }

    async fn submitted_delivery(
        &self,
        instructions: &Instructions,
        p: &ReportParams,
    ) -> Result<InstructionDelivery, RpcError> {
        let node: RailNode = self
            .rail()
            .await?
            .into_iter()
            .find(|n| n.id == p.id)
            .ok_or_else(|| RpcError::not_found("reporting Agent is gone"))?;
        let attempt = node.attempt();
        report_delivery(
            instructions,
            attempt.as_ref().map(contracts::agent::Ordinal::as_str),
            &p.delivery,
        )
    }

    async fn result_report(
        &self,
        conn: &Conn,
        messages: &Messages,
        mut p: ReportParams,
    ) -> Result<(ResultReport, bool), RpcError> {
        let progress = ProgressParams {
            project: p.project.clone(),
            id: p.id.clone(),
        };
        let instructions = self.result_instructions(conn, &progress).await?;
        let reports = messages.result_reports(&p.id)?;
        self.check_reporter(conn, &p)?;
        let delivery = self.submitted_delivery(&instructions, &p).await?;
        if let Some(previous) = reports.iter().find(|r| r.request.key == p.key) {
            let mut replay = previous.clone();
            replay.request = p;
            replay.author = conn.actor.clone();
            replay.attempt = delivery.attempt.clone();
            return Ok((messages.record_result(replay)?, false));
        }
        let index = instructions
            .revisions
            .iter()
            .position(|r| r.revision == delivery.revision)
            .ok_or_else(|| RpcError::not_found("instruction revision is absent"))?;
        let instruction = instructions
            .revisions
            .get(index)
            .cloned()
            .ok_or_else(|| RpcError::not_found("instruction revision is absent"))?;
        let order_revision = instructions
            .revisions
            .iter()
            .take(index + 1)
            .rev()
            .find(|r| matches!(r.instruction, contracts::agent::Instruction::Order { .. }))
            .map(|r| r.revision.clone());
        let publication = self.reported_output(conn, &mut p).await?;
        if publication.as_ref().is_some_and(|p| p.maker != conn.actor) {
            return Err(RpcError::forbidden("output belongs to another maker"));
        }
        let report = messages.record_result(ResultReport {
            report: String::new(),
            author: conn.actor.clone(),
            attempt: delivery.attempt.clone(),
            home: instructions.home,
            order_revision,
            request: p,
            instruction,
            publication,
        })?;
        Ok((report, true))
    }

    async fn named_report(
        &self,
        conn: &Conn,
        messages: &Messages,
        progress: &ProgressParams,
        report: &str,
    ) -> Result<(Vec<ResultReport>, ResultReport), RpcError> {
        self.result_instructions(conn, progress).await?;
        let reports = messages.result_reports(&progress.id)?;
        let named = reports
            .iter()
            .find(|r| r.report == report)
            .cloned()
            .ok_or_else(|| RpcError::not_found("result report is absent"))?;
        Ok((reports, named))
    }

    async fn result_accept(
        &self,
        conn: &Conn,
        messages: &Messages,
        p: AcceptResultParams,
    ) -> Result<ResultAcceptance, RpcError> {
        let progress = ProgressParams {
            project: p.project,
            id: p.id,
        };
        let (_, report) = self
            .named_report(conn, messages, &progress, &p.report)
            .await?;
        if conn.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not accept a result"));
        }
        let acceptance = ResultAcceptance {
            actor: conn.actor.clone(),
            evidence: p.evidence.into(),
        };
        messages.accept_result(&report.report, &acceptance)?;
        Ok(acceptance)
    }

    async fn result_resolve(
        &self,
        conn: &Conn,
        messages: &Messages,
        p: ResolveResultParams,
        now: i64,
    ) -> Result<ResultObservation, RpcError> {
        if conn.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not authorize an external resolution source",
            ));
        }
        let progress = ProgressParams {
            project: p.project,
            id: p.id,
        };
        let (_, named) = self
            .named_report(conn, messages, &progress, &p.report)
            .await?;
        let report = &named;
        if report.request.state != ResultState::UnknownEffect {
            return Err(RpcError::conflict(
                "external resolution requires an unknown-effect report",
            ));
        }
        let observation = read_resolution(&p.source, report, &conn.actor, now).await;
        messages.observe_result(&report.report, &observation)?;
        Ok(observation)
    }

    async fn result_verify(
        &self,
        conn: &Conn,
        messages: &Messages,
        p: ResultId,
    ) -> Result<ResultObservation, RpcError> {
        let progress = ProgressParams {
            project: p.project,
            id: p.id,
        };
        let (reports, named) = self
            .named_report(conn, messages, &progress, &p.report)
            .await?;
        let report = &named;
        let unresolved = Self::unresolved_reports(messages, &reports)?;
        if let Some(resolved) = messages
            .result_observations(&report.report)?
            .into_iter()
            .rev()
            .find(|o| matches!(o, ResultObservation::Resolved { .. }))
        {
            return Ok(resolved);
        }
        let availability = self.result_availability(conn, report).await?;
        let observation = self.observe_result(conn, report, &availability).await;
        let observation = if matches!(observation, ResultObservation::Passed { .. })
            && unresolved
                .iter()
                .any(|r| r.request.target.id == report.request.target.id)
        {
            unknown("an unresolved external effect requires authoritative exact-version resolution")
        } else {
            observation
        };
        messages.observe_result(&report.report, &observation)?;
        Ok(observation)
    }

    async fn observe_result(
        &self,
        conn: &Conn,
        report: &ResultReport,
        availability: &Resolution,
    ) -> ResultObservation {
        let output_needed = !matches!(report.request.check, ResultCheck::PadPick { .. });
        if let (Resolution::Unavailable { cause }, true) = (availability, output_needed) {
            let cause = match cause {
                UnavailableCause::MissingRevision => "the published revision is missing or removed",
                UnavailableCause::IntegrityFailure => {
                    "the retained bytes failed their integrity check"
                }
                UnavailableCause::AccessRevoked => "access to the published revision was revoked",
                UnavailableCause::SourceUnknown => "the publication source is unknown",
                UnavailableCause::MaterializationFailed => {
                    "the exact published revision could not be opened"
                }
            };
            return unknown(cause);
        }
        match &report.request.check {
            ResultCheck::Publication { sha256 } => {
                if report.request.state == ResultState::UnknownEffect {
                    return unknown(
                        "publication integrity cannot establish whether an external effect happened",
                    );
                }
                match availability {
                    Resolution::Retained { sha256: actual, .. } if actual == sha256 => {
                        ResultObservation::Passed {
                            revision: actual.clone(),
                        }
                    }
                    _ => unknown(
                        "the declared digest does not match retained bytes, or the target is external",
                    ),
                }
            }
            ResultCheck::PrChecks {
                repository,
                number,
                head,
            } => {
                let url = format!("https://{repository}/pull/{number}");
                if report.request.target.revision != *head
                    || !matches!(report.publication.as_ref().map(|p| &p.target), Some(PublishedTarget::External {url:actual,..}) if actual == &url)
                {
                    return unknown(
                        "the declared PR/head does not name this exact target/output version",
                    );
                }
                let read = crate::pr_checks::read(
                    &self.agents,
                    &self.ctx(conn.actor.clone()),
                    &report.request.id,
                )
                .await;
                match crate::pr_checks::decide(head, repository, *number, &read) {
                    crate::pr_checks::Verdict::Match => {
                        let Some(revision) =
                            read.ok().and_then(|r| r.evidence).and_then(|e| e.revision)
                        else {
                            return unknown("the authoritative check has no observation revision");
                        };
                        ResultObservation::Passed { revision }
                    }
                    crate::pr_checks::Verdict::Invalidate(cause)
                    | crate::pr_checks::Verdict::Wait(cause) => unknown(cause),
                }
            }
            ResultCheck::PadPick { pad, block } => {
                let (pads, name) = (std::sync::Arc::clone(&self.pads), pad.clone());
                let read = agents::lane::unlaned()
                    .joined(move || pads.get(&name))
                    .await;
                let picked = matches!(read, Ok(Ok(Some(found)))
                    if found.picks.iter().any(|p| p.block == *block && p.who.kind == ActorKind::User));
                if picked {
                    ResultObservation::Passed {
                        revision: format!("{pad}: {block}"),
                    }
                } else {
                    unknown(format!("no pick by the user in {block}"))
                }
            }
            ResultCheck::Unsupported { source } => {
                unknown(format!("unsupported authoritative source: {source}"))
            }
        }
    }
}

async fn read_resolution(
    source: &str,
    report: &ResultReport,
    authorizer: &contracts::Actor,
    now: i64,
) -> ResultObservation {
    let Ok(url) = url::Url::parse(source) else {
        return unknown("the authoritative source URL is invalid");
    };
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
    {
        return unknown(
            "use an HTTPS receipt source without embedded credentials or fragments (literal loopback HTTP is supported)",
        );
    }
    let bytes = match fetch_receipt(url.as_str()).await {
        Ok(bytes) => bytes,
        Err(cause) => return unknown(cause),
    };
    let Ok(evidence) = serde_json::from_slice::<ResultResolution>(&bytes) else {
        return unknown("the authoritative source did not return a supported receipt");
    };
    if evidence.target != report.request.target {
        return unknown("the authoritative receipt names another target or version");
    }
    if evidence.observed_at < now.saturating_sub(60) || evidence.observed_at > now.saturating_add(5)
    {
        return unknown(
            "the authoritative receipt is stale or its observation time is in the future",
        );
    }
    if let ResultOutcome::Inconclusive { cause } = &evidence.outcome {
        return unknown(format!("the authoritative source is inconclusive: {cause}"));
    }
    ResultObservation::Resolved {
        source: source.into(),
        authorizer: authorizer.clone(),
        evidence,
    }
}

async fn fetch_receipt(url: &str) -> Result<Vec<u8>, String> {
    use tokio::io::AsyncReadExt;
    const LIMIT: usize = 65536;
    let mut child = rpc::busy::async_command("curl")
        .args([
            "-q",
            "--silent",
            "--max-time",
            "5",
            "--noproxy",
            "*",
            "--proto",
            "=http,https",
            "--header",
            "Cache-Control: no-cache",
            "--write-out",
            "%{stderr}%{http_code}",
            "--url",
            url,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "the authoritative source reader could not start".to_string())?;
    let (Some(mut out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err("the authoritative source reader could not start".to_string());
    };
    let mut body = Vec::new();
    let read = (&mut out)
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut body)
        .await;
    let oversized = body.len() > LIMIT;
    if oversized {
        let _ = tokio::io::copy(&mut out, &mut tokio::io::sink()).await;
    }
    let mut tail = Vec::new();
    let _ = err.read_to_end(&mut tail).await;
    let status = child.wait().await;
    let code = String::from_utf8_lossy(&tail);
    let code = code
        .trim()
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
    let code: u16 = code.parse().unwrap_or(0);
    if code != 0 && !(200..300).contains(&code) {
        return Err(format!("the authoritative source returned HTTP {code}"));
    }
    if oversized && code != 0 {
        return Err("the authoritative receipt exceeds 64 KiB".into());
    }
    let cut_short = status
        .as_ref()
        .is_ok_and(|s| matches!(s.code(), Some(18 | 56)));
    if code != 0 && cut_short {
        return Err("the authoritative receipt could not be read completely".into());
    }
    if !status.is_ok_and(|s| s.success()) || code == 0 {
        return Err(
            "the authoritative source was unavailable or did not answer within five seconds".into(),
        );
    }
    if read.is_err() {
        return Err("the authoritative receipt could not be read completely".into());
    }
    Ok(body)
}

fn order_of<'a>(instructions: &'a Instructions, revision: &str) -> Option<&'a str> {
    let at = instructions
        .revisions
        .iter()
        .position(|r| r.revision == revision)?;
    instructions
        .revisions
        .iter()
        .take(at + 1)
        .rev()
        .find(|r| matches!(r.instruction, contracts::agent::Instruction::Order { .. }))
        .map(|r| r.revision.as_str())
}

pub(crate) fn report_delivery(
    instructions: &Instructions,
    attempt: Option<&str>,
    named: &str,
) -> Result<InstructionDelivery, RpcError> {
    let submitted = contracts::agent::InstructionState::Submitted;
    let current = instructions.current.as_deref();
    let answers_order = |d: &InstructionDelivery| {
        current.is_some() && order_of(instructions, &d.revision) == current
    };
    let named_delivery = instructions.deliveries.iter().find(|d| d.id == named);
    if let Some(delivery) = named_delivery.filter(|d| {
        d.state == submitted && (attempt == Some(d.attempt.as_str()) || answers_order(d))
    }) {
        return Ok(delivery.clone());
    }
    let expected = instructions
        .deliveries
        .iter()
        .rev()
        .filter(|d| d.state == submitted)
        .find(|d| attempt == Some(d.attempt.as_str()) || answers_order(d));
    let said = match (current, expected) {
        (None, _) => "report does not name a submitted instruction; the Agent has no open Work order".to_owned(),
        (_, Some(d)) => format!(
            "report does not name a submitted instruction of this Work order; expected delivery {}",
            d.id
        ),
        (_, None) => "report does not name a submitted instruction; no instruction of this Work order is submitted yet".to_owned(),
    };
    Err(RpcError::conflict(&said))
}

#[cfg(test)]
mod tests {
    use super::fetch_receipt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn serve(reply: Vec<u8>, hold: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(&reply).await;
            if hold {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        });
        url
    }

    fn reply(status: &str, declared: usize, body: &[u8]) -> Vec<u8> {
        let mut r =
            format!("HTTP/1.1 {status}\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n")
                .into_bytes();
        r.extend_from_slice(body);
        r
    }

    #[tokio::test]
    async fn u3078l_a_non_success_status_wins_over_an_oversized_body() {
        let body = vec![b'x'; 70_000];
        let url = serve(reply("503 Service Unavailable", body.len(), &body), false).await;
        assert_eq!(
            fetch_receipt(&url).await.unwrap_err(),
            "the authoritative source returned HTTP 503"
        );
    }

    #[tokio::test]
    async fn u3078l_a_truncated_body_is_not_reported_as_unavailable() {
        let url = serve(reply("200 OK", 1000, b"{\"a\":"), false).await;
        assert_eq!(
            fetch_receipt(&url).await.unwrap_err(),
            "the authoritative receipt could not be read completely"
        );
    }

    #[tokio::test]
    async fn u3078l_other_failures_keep_their_causes() {
        let body = vec![b'x'; 70_000];
        let url = serve(reply("200 OK", body.len(), &body), false).await;
        assert_eq!(
            fetch_receipt(&url).await.unwrap_err(),
            "the authoritative receipt exceeds 64 KiB"
        );
        let url = serve(reply("200 OK", 10, b"ab"), true).await;
        assert_eq!(
            fetch_receipt(&url).await.unwrap_err(),
            "the authoritative source was unavailable or did not answer within five seconds"
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        drop(l);
        assert_eq!(
            fetch_receipt(&url).await.unwrap_err(),
            "the authoritative source was unavailable or did not answer within five seconds"
        );
    }
}
