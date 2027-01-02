use contracts::ActorKind;
use contracts::agent::{InstructionDelivery, Instructions, RailNode};
use contracts::deliverable::{PublishedTarget, Resolution, UnavailableCause};
use contracts::message::*;
use messages::Messages;
use rpc::{Module, RpcError};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

use crate::{Conn, Daemon};

fn unknown(cause: impl Into<String>) -> ResultObservation {
    ResultObservation::Unknown {
        cause: cause.into(),
        action:
            "Inspect the exact published result and its authoritative source; never repeat an uncertain effect to find out"
                .into(),
    }
}

fn uncertain(reports: &[ResultReport], report: &ResultReport) -> bool {
    reports.iter().any(|r| {
        r.request.state == ResultState::UnknownEffect
            && r.request.target.id == report.request.target.id
    })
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
        const OWN_PROJECT: [&str; 10] = [
            "message.report",
            "message.progress",
            "message.reconcileWork",
            "message.resumeWork",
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
        if is_report_key(text) {
            return RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!(
                    "`{text}` is a report key, not an Agent; `id` takes an Agent name, id or `me`"
                ),
            );
        }
        let Some(message) = text
            .parse::<u32>()
            .ok()
            .and_then(|id| self.holder().ok()?.find(id).ok()?)
        else {
            if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
                return self.left_the_rail(text, error).await;
            }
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
        let gone = self.had_an_agent_id(text).await;
        let said = match gone {
            Some(_) => format!(
                "Agent `{text}` is no longer on the Rail, and `{text}` is also a Message; {hint}"
            ),
            None => format!("`{text}` is a Message, but `id` takes an Agent; {hint}"),
        };
        RpcError::new(rpc::code::INVALID_PARAMS, said)
    }

    async fn had_an_agent_id(&self, text: &str) -> Option<()> {
        let owned = text.to_owned();
        self.read_index(move |db| {
            db.query_row(
                "SELECT 1 FROM instruction_revisions r WHERE r.agent = ?1 AND NOT EXISTS(SELECT 1 FROM nodes WHERE id = CAST(r.agent AS INTEGER)) LIMIT 1",
                [owned],
                |_| Ok(()),
            )
            .optional()
        })
        .await
        .ok()
        .flatten()
    }

    async fn left_the_rail(&self, text: &str, mut error: RpcError) -> RpcError {
        if self.had_an_agent_id(text).await.is_none() {
            return error;
        }
        let names = error
            .message
            .find("available Agent Rail names")
            .map(|at| format!("; {}", &error.message[at..]))
            .unwrap_or_default();
        error.message = format!(
            "Agent `{text}` is no longer on the Rail; `id` takes an Agent name, id or `me`{names}"
        );
        error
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
        let order = p.order == Some(true);
        let mut progress = self.result_progress(conn, self.holder()?, &p).await?;
        if order {
            for delivery in &mut progress.instructions.deliveries {
                delivery.text.clear();
            }
        } else {
            progress.instructions.revisions.clear();
            progress.instructions.deliveries.clear();
        }
        Ok(progress)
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
        let report = report.clone();
        tokio::spawn(async move {
            let Ok(messages) = me.holder() else { return };
            if let Err(error) = me.result_verify(&conn, messages, &report).await {
                log::warn!("report check failed: {}", error.message);
            }
        });
    }

    pub(super) async fn result_progress(
        &self,
        conn: &Conn,
        messages: &Messages,
        p: &ProgressParams,
    ) -> Result<Progress, RpcError> {
        let instructions = self.result_instructions(conn, p).await?;
        let reports = messages.result_reports(&p.id)?;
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
            let current = report.request.state == ResultState::UnknownEffect
                || (!uncertain(&reports, report)
                    && present
                    && instructions.current == report.order_revision
                    && instructions
                        .revisions
                        .iter()
                        .position(|r| r.revision == report.instruction_revision)
                        .is_some_and(|at| at >= substantive)
                    && !reports
                        .iter()
                        .skip(index + 1)
                        .any(|later| later.request.target.id == report.request.target.id));
            results.push(ResultProgress {
                report: report.clone(),
                current,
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
            order: None,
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
            instruction_revision: delivery.revision.clone(),
            publication,
        })?;
        Ok((report, true))
    }

    async fn result_verify(
        &self,
        conn: &Conn,
        messages: &Messages,
        report: &ResultReport,
    ) -> Result<(), RpcError> {
        let availability = self.result_availability(conn, report).await?;
        let observation = self.observe_result(conn, report, &availability).await;
        let observation = if matches!(observation, ResultObservation::Passed { .. })
            && uncertain(&messages.result_reports(&report.request.id)?, report)
        {
            unknown("an earlier report left this target's external effect uncertain")
        } else {
            observation
        };
        messages.observe_result(&report.report, &observation)?;
        Ok(())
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

fn is_report_key(text: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    text.strip_prefix("report-").is_some_and(|rest| {
        let mut parts = rest.splitn(2, '-');
        parts.next().is_some_and(digits) && parts.next().is_none_or(digits)
    })
}
