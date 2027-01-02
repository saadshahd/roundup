#![deny(clippy::too_many_lines)]

use crate::Kind;
use contracts::Status;

use crate::claude_code;
use crate::{Observation, Run};

pub(crate) struct Facts {
    pub(crate) signal: bool,
    pub(crate) program: bool,
    pub(crate) prompt: bool,
    pub(crate) user_submit: bool,
    pub(crate) session_start: bool,
    pub(crate) title: bool,
    pub(crate) star: bool,
    pub(crate) exited: bool,
    pub(crate) over: bool,
    pub(crate) acks: bool,
    pub(crate) quiet: bool,
}

impl Facts {
    pub(crate) fn of(observation: &Observation) -> Self {
        let (prompt, user_submit, session_start) = match observation {
            Observation::Signal(payload) => {
                let seen = crate::hooks::see(payload);
                (
                    seen.prompt.is_some() || seen.turn_start,
                    seen.prompt
                        .is_some_and(|prompt| !prompt.starts_with(claude_code::LEAD_IN)),
                    seen.session_start,
                )
            }
            _ => (false, false, false),
        };
        Self {
            signal: matches!(observation, Observation::Signal(_)),
            program: matches!(observation, Observation::Program { .. }),
            prompt,
            user_submit,
            session_start,
            title: matches!(observation, Observation::Title(_)),
            star: matches!(observation, Observation::Title(title) if title.starts_with('✳')),
            exited: matches!(observation, Observation::Exit { .. }),
            over: matches!(observation, Observation::Exit { .. } | Observation::Stopped),
            acks: matches!(
                observation,
                Observation::Title(_) | Observation::Tick | Observation::QuietPrompt
            ),
            quiet: matches!(observation, Observation::QuietPrompt),
        }
    }

    pub(crate) fn starts_input(&self, run: &Run) -> bool {
        self.prompt && !run.input_started()
    }
}

pub(crate) enum Effect {
    SubmitSteer,
    AckLaunchPrompt,
    UserSubmitted,
    ShowOnRail,
    RailChanged,
    Completed(contracts::event::Completion),
    SettleSteer,
    AckInterrupt(bool),
    Exit,
    SaveBackground(Option<crate::Retained>),
    SaveFinished(u64),
    Publish(Status),
    Name(Option<String>),
    Title,
    Judge(std::sync::Arc<crate::stop_judge::UnclearStop>),
}

pub(crate) fn decide(
    run: &mut Run,
    id: &str,
    observation: Observation,
    facts: &Facts,
    now: i64,
    first_prompt: Option<Option<String>>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    if matches!(&observation, Observation::Program { status, .. } if status.kind == Kind::Done) {
        run.note_prompted();
    }
    if facts.user_submit {
        effects.push(Effect::UserSubmitted);
    }
    if facts.prompt {
        run.note_prompted();
        effects.push(Effect::SubmitSteer);
    } else if facts.over {
        run.finish_waits();
    }
    let working_report =
        matches!(&observation, Observation::Program { status, .. } if status.kind == Kind::Working);
    if (facts.signal || working_report) && run.first().awaiting_launch_receipt() {
        effects.push(Effect::AckLaunchPrompt);
    }
    let was = run.view().clone();
    let was_kind = was.status.as_ref().map(|status| status.kind);
    let (changed, completion_changed) = run.observe(observation);
    let changed = changed.or_else(|| {
        if !facts.exited || run.ended() || run.asleep().is_some() {
            return None;
        }
        let mut status = run.view().status.clone()?;
        status.since = now;
        Some(status)
    });
    let kind_after = run.view().status.as_ref().map(|status| status.kind);
    if crate::rail_view::visibility_protection(kind_after).is_some() {
        effects.push(Effect::ShowOnRail);
    }
    if was.final_text != run.view().final_text || completion_changed {
        effects.push(Effect::RailChanged);
    }
    if let Some(turn) = run.view().completed_turn.as_deref()
        && was.completed_turn.as_deref() != Some(turn)
    {
        effects.push(Effect::Completed(contracts::event::Completion {
            maker: id.to_owned(),
            attempt: run.attempt().to_string(),
            turn: turn.to_owned(),
        }));
    }
    let moved = changed
        .as_ref()
        .is_some_and(|status| Some(status.kind) != was_kind);
    if facts.signal && (facts.session_start || moved) {
        effects.push(Effect::SettleSteer);
    }
    let dismissed = (facts.signal || facts.program || facts.title)
        && was_kind == Some(Kind::NeedsYou)
        && changed
            .as_ref()
            .is_some_and(|status| matches!(status.kind, Kind::Idle | Kind::Working));
    let idle = changed
        .as_ref()
        .is_some_and(|status| status.kind == Kind::Idle);
    if dismissed || facts.acks && idle {
        effects.push(Effect::AckInterrupt(facts.quiet && idle));
    }
    if facts.exited {
        effects.push(Effect::Exit);
    }
    if run.view().retained != was.retained {
        effects.push(Effect::SaveBackground(run.view().retained.clone()));
    }
    if run.finished_unsaved() {
        effects.push(Effect::SaveFinished(run.view().finished));
    }
    effects.extend(changed.filter(|_| !run.relaunching()).map(Effect::Publish));
    if run.view().unclear != was.unclear {
        effects.extend(run.view().unclear.clone().map(Effect::Judge));
    }
    let titles = facts.signal && run.title_pending() && first_prompt.is_none();
    effects.extend(first_prompt.map(Effect::Name));
    if titles {
        effects.push(Effect::Title);
    }
    effects
}

pub(crate) fn first_prompt(observation: &Observation) -> Option<Option<String>> {
    match observation {
        Observation::Signal(payload) => crate::hooks::see(payload)
            .prompt
            .filter(|prompt| !crate::order::is_clarification_steer(prompt))
            .map(crate::name::from_prompt),
        _ => None,
    }
}
