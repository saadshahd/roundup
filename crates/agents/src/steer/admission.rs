use std::ops::ControlFlow;

use super::*;

pub(super) struct Admission {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) text: String,
    pub(super) first: Option<String>,
    pub(super) verbatim: bool,
    pub(super) record_attempt: Option<String>,
    pub(super) has_record: bool,
    pub(super) retry_enter: bool,
}

pub(super) type AdmittedWrite = (
    String,
    contracts::agent::Ordinal,
    oneshot::Receiver<()>,
    Option<Arc<Mutex<bool>>>,
);

impl Shared {
    pub(super) fn admit(
        shared: &Shared,
        want: &Admission,
    ) -> Result<
        ControlFlow<AdmittedWrite, tokio::sync::watch::Receiver<Option<FirstSteerCompletion>>>,
        SteerError,
    > {
        let not_found = |name: &str| PromptError::NotFound {
            id: want.id.clone(),
            name: name.to_owned(),
        };
        let mut runs = shared.runs();
        let Some(Slot::Running(run)) = runs.slot_mut(&want.id) else {
            return Err(SteerError::Refused(match runs.slot(&want.id) {
                Some(Slot::Starting { .. } | Slot::Resuming { .. }) => PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind: Kind::Working,
                },
                _ => not_found(&want.name),
            }));
        };
        if (run.relaunching() || run.resumed_cold() && !want.verbatim)
            && want.first.is_none()
            && !want.has_record
        {
            return Err(SteerError::Refused(PromptError::Busy {
                id: want.id.clone(),
                name: want.name.clone(),
                kind: Kind::Working,
            }));
        }
        if want
            .first
            .as_deref()
            .is_some_and(|attempt| attempt != run.attempt())
            || run.ended()
            || run.closing()
            || run.view().ended
        {
            return Err(SteerError::Refused(not_found(&want.name)));
        }
        let kind = run
            .view()
            .status
            .as_ref()
            .map_or(Kind::Working, |status| status.kind);
        let takes_typing = run.view().status.as_ref().is_some_and(crate::takes_typing);
        if let Some(attempt) = want.record_attempt.as_deref() {
            if run.attempt() != attempt {
                return Err(SteerError::Refused(not_found(&want.name)));
            }
            let started = run.session_started();
            if started.is_some_and(|started| {
                tokio::time::Instant::now() >= started + START_DOOR_ACK_BOUND
            }) {
                return Err(SteerError::Refused(shared.not_accepted(
                    &want.id,
                    want.name.clone(),
                    run.terminal_id(),
                    false,
                )));
            }
            if started.is_none() || !run.starred() || kind != Kind::Idle {
                return Err(SteerError::Refused(PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind,
                }));
            }
        }
        if !want.verbatim
            && want.first.is_none()
            && !want.has_record
            && matches!(kind, Kind::Idle)
            && shared
                .terminals
                .read_screen(run.terminal_id(), None)
                .is_ok_and(|screen| crate::jobs::prompt_holds_text(&screen.lines))
        {
            return Err(SteerError::Refused(PromptError::Busy {
                id: want.id.clone(),
                name: want.name.clone(),
                kind,
            }));
        }
        let ahead = run.first().pending() && want.first.is_none();
        // An idle Signal can precede the first Steer's task resuming from its ack.
        // Subscribe under the admission lock so Busy cannot miss the final wake-up.
        if ahead
            && matches!(kind, Kind::Idle | Kind::Error | Kind::Done)
            && run.first().acknowledged()
            && let Some(completion) = run.first().subscribe()
        {
            Ok(ControlFlow::Continue(completion))
        } else {
            if ahead
                || !takes_typing
                || run
                    .steer()
                    .is_some_and(|steer| !steer.submitted.is_closed())
            {
                return Err(SteerError::Refused(PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind,
                }));
            }
            let (steer, submitted) = oneshot::channel();
            // A7498a: a Mode's first prompt is typed as a Door's is, so a slash command
            // counts A2698a's acceptances too.
            let slash_written = (want.verbatim
                && (want.first.is_none() || want.retry_enter)
                && want.text.starts_with('/'))
            .then(|| Arc::new(Mutex::new(false)));
            run.wait_for_steer(SteerWait {
                signals: run.signals(),
                submitted: steer,
                slash_written: slash_written.clone(),
            });
            // The first Steer stays ahead of Messages through physical completion.
            if want.first.is_some() {
                run.first_mut().begin_write();
            }
            Ok(ControlFlow::Break((
                run.terminal_id().to_owned(),
                run.ordinal().clone(),
                submitted,
                slash_written,
            )))
        }
    }
}
