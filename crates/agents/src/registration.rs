use super::*;
use crate::core::{State, here};
use crate::id::AgentId;

impl State<'_> {
    pub(super) fn finish_starting(
        &self,
        id: &str,
        attempt: &str,
        build: impl FnOnce(bool) -> Run,
    ) -> Result<Vec<String>, RpcError> {
        let shared = self.shared();
        let _after = crate::events::AfterGuards(shared);
        let mut rail = self.rail();
        let mut runs = self.runs();
        if !matches!(runs.slot(id), Some(Slot::Starting { attempt: active, .. }) if active.as_str() == attempt)
        {
            return Err(RpcError::conflict(format!(
                "{}: stale start completion",
                rail.name_or_gone(id)?
            )));
        }
        let Some(Slot::Starting { named, parked, .. }) = runs.take(id) else {
            return Err(RpcError::internal(format!(
                "{id} is not Starting although it was just checked"
            )));
        };
        let mut run = build(named);
        if run.input_started()
            && let Err(error) = shared.save_input_started(id, run.attempt())
        {
            runs.put(id, Slot::Running(run));
            return Err(error);
        }
        run.observe(Observation::Finished(
            crate::rail_view::finished_of(&rail, id).unwrap_or_default(),
        ));
        let mut prompts = Vec::new();
        for (actor, payload) in parked {
            if let Err(err) = save_signal_conversation(&mut rail, &run, id, &payload) {
                runs.put(id, Slot::Running(run));
                return Err(err);
            }
            let first_prompt = crate::hooks::see(&payload).prompt.map(name::from_prompt);
            let Some(agent) = runs.agent_mut(id) else {
                runs.put(id, Slot::Running(run));
                return Err(RpcError::internal(format!(
                    "{id} is not in runs while it starts"
                )));
            };
            let agent_facts = &mut agent.facts;
            match shared.apply(
                Some(&mut *rail),
                &mut run,
                agent_facts,
                id,
                &actor,
                Observation::Signal(payload),
                first_prompt,
            ) {
                Ok((prompt, _tick_at)) => prompts.extend(prompt),
                Err(err) => log::warn!(
                    "agents: could not apply a Signal parked for {id} while it was starting: {err}"
                ),
            }
        }
        runs.put(id, Slot::Running(run));
        Ok(prompts)
    }
}

impl Shared {
    pub(super) async fn finish_starting_on_core(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        build: impl FnOnce(bool) -> Run + Send + 'static,
    ) -> Result<Vec<String>, RpcError> {
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        self.on_state(here!(), move |state| {
            state.finish_starting(&id, &attempt, build)
        })
        .await
    }

    pub(super) fn finish_resuming(
        &self,
        rail: Option<&mut rail::Rail>,
        runs: &mut HashMap<AgentId, Agent>,
        id: &str,
        actor: Actor,
        payload: Value,
    ) -> Result<Applied, RpcError> {
        let Some(Slot::Resuming {
            mode,
            attempt,
            since,
            old,
            conversation_id,
            fork,
            cwd,
            prompt,
            starred,
            terminal_id,
            mut parked,
            done,
        }) = runs.take(id)
        else {
            return Err(RpcError::internal(format!("{id} is not Resuming")));
        };
        let ack = is_resume_ack(&payload, &conversation_id, fork || self.git.is_brought(id));
        let (terminal_id, rail) = match (terminal_id, rail) {
            (Some(terminal_id), Some(rail)) if ack => (terminal_id, rail),
            (terminal_id, rail) => {
                let fault = (ack && terminal_id.is_some() && rail.is_none()).then(|| {
                    RpcError::internal(format!("{id} resume ack arrived without the Rail locked"))
                });
                if fault.is_none() {
                    hold(id, &mut parked, actor, payload);
                }
                runs.put(
                    id,
                    Slot::Resuming {
                        mode,
                        attempt,
                        since,
                        old,
                        conversation_id,
                        fork,
                        cwd,
                        prompt,
                        starred,
                        terminal_id,
                        parked,
                        done,
                    },
                );
                return fault.map_or(Ok((None, None)), Err);
            }
        };
        self.promote_resuming(
            rail,
            runs,
            id,
            attempt,
            old,
            mode,
            cwd,
            prompt,
            starred,
            terminal_id,
            parked,
            done,
            actor,
            payload,
        )
    }

    pub(super) async fn promote_parked_resume_ack_on_core(self: &Arc<Self>, id: &str) {
        let id = id.to_owned();
        self.on_state(here!(), move |state| {
            Self::promote_parked_resume_ack(state, &id)
        })
        .await
    }

    fn promote_parked_resume_ack(state: &State<'_>, id: &str) {
        let this = state.shared();
        let adapter = Self::resume_adapter(state, id);
        let mut rail = state.rail();
        let mut runs = state.runs();
        let git_forked = this.git.is_brought(id);
        let ack = match runs.slot_mut(id) {
            Some(Slot::Resuming {
                conversation_id,
                fork,
                parked,
                terminal_id: Some(_),
                ..
            }) => parked
                .iter()
                .position(|(_, payload)| {
                    is_resume_ack(payload, conversation_id, *fork || git_forked)
                })
                .and_then(|position| parked.remove(position))
                .or_else(|| {
                    adapter
                        .and_then(|adapter| adapter.launch_ack(conversation_id))
                        .map(|payload| (Actor::daemon(), payload))
                }),
            _ => None,
        };
        let Some((ack_actor, ack_payload)) = ack else {
            return;
        };
        let Some(Slot::Resuming {
            mode,
            attempt,
            old,
            cwd,
            prompt,
            starred,
            terminal_id: Some(terminal_id),
            parked,
            done,
            ..
        }) = runs.take(id)
        else {
            log::warn!("agents: {id}'s Resuming slot vanished under the lock that checked it");
            return;
        };
        let promoted = this.promote_resuming(
            &mut rail,
            &mut runs,
            id,
            attempt.clone(),
            old,
            mode,
            cwd,
            prompt,
            starred,
            terminal_id,
            parked,
            done,
            ack_actor,
            ack_payload,
        );
        drop(runs);
        drop(rail);
        this.run_later();
        match promoted {
            Ok((Some(prompt), _)) => this.steer_first_prompt(id, &attempt, prompt),
            Ok((None, _)) => {}
            Err(err) => {
                log::warn!("agents: could not promote {id}'s already-parked resume ack: {err}")
            }
        }
    }

    fn resume_adapter(state: &State<'_>, id: &str) -> Option<crate::models::Adapter> {
        crate::rail::agent_id(id)
            .and_then(|agent| state.rail().node(agent))
            .ok()
            .and_then(|node| crate::models::adapter(node.engine().as_deref()).ok())
    }

    pub(super) fn ack_launch_prompt(
        &self,
        rail: Option<&mut rail::Rail>,
        run: &mut Run,
        id: &str,
    ) -> Result<(), RpcError> {
        if let Some(rail) = rail
            && let Some(delivery) =
                rail.first_instruction(crate::rail::agent_id(id)?, run.attempt())?
        {
            rail.instruction_state(&delivery, contracts::agent::InstructionState::Submitted)?;
        }
        run.first_mut().acknowledge_launch();
        Ok(())
    }

    fn abandon_resume(
        &self,
        runs: &mut HashMap<AgentId, Agent>,
        id: &str,
        attempt: Ordinal,
        old: Option<Box<Run>>,
        terminal_id: String,
        done: crate::resume::Done,
    ) -> RpcError {
        let error = RpcError::internal(format!("{id} is not in runs while it resumes"));
        self.fail_resume(
            runs,
            id,
            attempt,
            Abandoned {
                old,
                terminal_id: Some(terminal_id),
                done,
            },
            error.clone(),
        );
        error
    }

    #[allow(clippy::too_many_arguments)]
    fn promote_resuming(
        &self,
        rail: &mut rail::Rail,
        runs: &mut HashMap<AgentId, Agent>,
        id: &str,
        attempt: Ordinal,
        old: Option<Box<Run>>,
        mode: contracts::agent::ResumeMode,
        cwd: String,
        prompt: Option<String>,
        starred: bool,
        terminal_id: String,
        parked: VecDeque<(Actor, Value)>,
        done: crate::resume::Done,
        actor: Actor,
        payload: Value,
    ) -> Result<Applied, RpcError> {
        if let Err(err) = rail
            .attach_terminal(crate::rail::agent_id(id)?, &terminal_id)
            .map_err(RpcError::from)
        {
            self.fail_resume(
                runs,
                id,
                attempt,
                Abandoned {
                    old,
                    terminal_id: Some(terminal_id),
                    done,
                },
                RpcError::conflict(format!("cannot resume: {err}")),
            );
            return Err(err);
        }
        let clock = Arc::clone(&self.clock);
        let ordered_job = crate::rail::agent_id(id).is_ok_and(|agent| {
            rail.role(agent).ok().flatten() == Some(contracts::agent::SpawnRole::Job)
                && rail.node(agent).is_ok_and(|node| node.work().is_some())
        });
        let continued = ordered_job
            || old.as_ref().is_some_and(|old| old.input_started())
            || self.owner_input_started(id);
        let adapter = crate::rail::agent_id(id)
            .and_then(|agent| rail.node(agent))
            .ok()
            .and_then(|node| crate::models::adapter(node.engine().as_deref()).ok())
            .unwrap_or(crate::models::Adapter::ClaudeCode);
        let mut run = Run::resumed(
            adapter,
            clock,
            mode == contracts::agent::ResumeMode::Yolo,
            attempt.clone(),
            terminal_id.clone(),
            cwd,
            prompt,
            continued,
        );
        if run.input_started()
            && let Err(error) = self.save_input_started(id, run.attempt())
        {
            self.fail_resume(
                runs,
                id,
                attempt,
                Abandoned {
                    old,
                    terminal_id: Some(terminal_id),
                    done,
                },
                error.clone(),
            );
            return Err(error);
        }
        run.observe(Observation::Finished(
            crate::rail_view::finished_of(rail, id).unwrap_or_default(),
        ));
        for (parked_actor, parked_payload) in parked {
            let first_prompt = crate::hooks::see(&parked_payload)
                .prompt
                .map(name::from_prompt);
            let Some(agent) = runs.agent_mut(id) else {
                return Err(self.abandon_resume(runs, id, attempt, old, terminal_id, done));
            };
            let agent_facts = &mut agent.facts;
            if let Err(err) = self.apply(
                Some(rail),
                &mut run,
                agent_facts,
                id,
                &parked_actor,
                Observation::Signal(parked_payload),
                first_prompt,
            ) {
                log::warn!(
                    "agents: could not apply a Signal parked for {id} while it resumed: {err}"
                );
            }
        }
        if let Err(err) = save_signal_conversation(rail, &run, id, &payload) {
            let err = match rail.detach_terminal(crate::rail::agent_id(id)?) {
                Ok(()) => err,
                Err(detach) => RpcError::new(
                    err.code,
                    format!(
                        "{}; cannot detach Terminal {terminal_id}: {}",
                        err.message,
                        RpcError::from(detach).message
                    ),
                ),
            };
            self.fail_resume(
                runs,
                id,
                attempt,
                Abandoned {
                    old,
                    terminal_id: Some(terminal_id),
                    done,
                },
                RpcError::conflict(format!("cannot resume: {err}")),
            );
            return Err(err);
        }
        if starred {
            run.note_star();
        }
        let Some(agent) = runs.agent_mut(id) else {
            return Err(self.abandon_resume(runs, id, attempt, old, terminal_id, done));
        };
        let agent_facts = &mut agent.facts;
        let applied = self.apply(
            Some(rail),
            &mut run,
            agent_facts,
            id,
            &actor,
            Observation::Signal(payload),
            None,
        );
        let quiet = (!run.ended()).then(|| run.view().quiet_since).flatten();
        self.rail_view.set_quiet(id, quiet);
        if let Err(err) = rail.forget_run_end(crate::rail::agent_id(id)?) {
            log::warn!("agents: {id}: its last End cause was not cleared: {err}");
        }
        runs.put(id, Slot::Running(run));
        done.send_replace(Some(Ok(())));
        applied
    }
}

const PARKED_BOUND: usize = 8;

pub(super) fn hold(id: &str, parked: &mut VecDeque<(Actor, Value)>, actor: Actor, payload: Value) {
    if parked.len() >= PARKED_BOUND {
        parked.pop_front();
        log::warn!(
            "agents: dropping the oldest Signal parked for {id}: more than {PARKED_BOUND} arrived \
             before it was registered"
        );
    }
    parked.push_back((actor, payload));
}

pub(super) fn save_signal_conversation(
    rail: &mut rail::Rail,
    run: &Run,
    id: &str,
    payload: &Value,
) -> Result<(), RpcError> {
    let Some(conversation_id) = crate::hooks::see(payload).conversation else {
        return Ok(());
    };
    let agent = crate::rail::agent_id(id)?;
    let named = (conversation_id.to_owned(), run.cwd().to_owned());
    if rail.conversation(agent)?.as_ref() != Some(&named) {
        rail.save_conversation(agent, conversation_id, run.cwd())?;
    }
    if rail.conversation_yolo(agent)? != run.yolo() {
        rail.save_conversation_yolo(agent, run.yolo())?;
    }
    Ok(())
}

pub(super) fn save_late_conversation(
    rail: &mut rail::Rail,
    id: &str,
    attempt: &str,
    folder: &str,
    observation: &Observation,
) -> Result<bool, RpcError> {
    let Observation::Signal(payload) = observation else {
        return Ok(false);
    };
    let Some(conversation_id) = crate::hooks::see(payload).conversation else {
        return Ok(false);
    };
    let agent = crate::rail::agent_id(id)?;
    let Ok(node) = rail.node(agent) else {
        return Ok(false);
    };
    if node.attempt().is_none_or(|last| last.as_str() != attempt) || rail.has_conversation(agent)? {
        return Ok(false);
    }
    let worktree = node.worktree().map(|worktree| worktree.path);
    rail.save_conversation(
        agent,
        conversation_id,
        worktree.as_deref().unwrap_or(folder),
    )?;
    Ok(true)
}

pub(super) fn is_resume_ack(payload: &Value, conversation_id: &str, forked: bool) -> bool {
    let seen = crate::hooks::see(payload);
    match seen.source {
        Some(Source::Resume) => seen.conversation == Some(conversation_id),
        Some(Source::Fork) => forked && seen.conversation.is_some(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::Watched;

    #[tokio::test]
    async fn a2703a_errors_use_rail_names() {
        let watched = Watched::named();
        for (id, name) in [("7013", "sad"), ("8013", "an Agent that is gone")] {
            let error = crate::core::State::of(&watched.shared)
                .finish_starting(id, "stale", |_| unreachable!())
                .unwrap_err();
            assert!(
                error.message.contains(name) && !error.message.contains(id),
                "{error}"
            );
        }
    }

    #[test]
    fn u6266c_a_fork_session_start_acknowledges_a_resume_in_a_fork() {
        let fork = serde_json::json!({
            "hook_event_name": "SessionStart",
            "source": "fork",
            "session_id": "22222222-2222-4222-8222-222222222222",
        });
        let saved = "11111111-1111-4111-8111-111111111111";
        assert!(super::is_resume_ack(&fork, saved, true));
        assert!(!super::is_resume_ack(&fork, saved, false));
    }

    struct Gated {
        entered: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
        gate: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    }

    #[async_trait::async_trait]
    impl crate::claude_code::Provider for Gated {
        async fn answer(
            &self,
            _: crate::claude_code::Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: std::time::Duration,
        ) -> Result<serde_json::Value, String> {
            Err("gated".into())
        }

        async fn decide(
            &self,
            _: crate::claude_code::Point,
            _: String,
            _: Vec<contracts::decide::Question>,
            _: std::time::Duration,
        ) -> Result<Vec<contracts::decide::Answer>, String> {
            let _ = self.entered.lock().unwrap().send(());
            let _ = self.gate.lock().unwrap().recv();
            Err("gated".into())
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ae11666b_agent_tree_answers_while_advice_is_asked() {
        use std::collections::VecDeque;
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        use contracts::Actor;
        use contracts::agent::{NodeKind, Ordinal};
        use serde_json::json;

        use crate::agent::Runs;
        use crate::{Agent, Observation, Slot};

        let conversation = "00000000-0000-4000-8000-000000000001";
        let ask = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
            "tool_input": {"command": "ls"}});
        let ack = json!({"hook_event_name": "SessionStart", "source": "resume",
            "session_id": conversation});
        for case in ["finish_starting", "finish_resuming", "promote_resuming"] {
            let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
            let Ok(mut shared) = Arc::try_unwrap(shared) else {
                panic!("a second holder of Shared");
            };
            let shared = Arc::new_cyclic(|me| {
                shared.me = me.clone();
                shared
            });
            let (release, gate) = std::sync::mpsc::channel();
            let (entered, asked_of) = std::sync::mpsc::channel();
            let gated = Arc::new(Gated {
                entered: std::sync::Mutex::new(entered),
                gate: std::sync::Mutex::new(gate),
            });
            shared.decide.bind(gated.clone());
            shared.decide.publish(crate::claude_code::Toggles {
                permission_advice: true,
                ..Default::default()
            });
            let id = shared
                .rail()
                .insert(NodeKind::Agent, "a", None, Some("1"))
                .unwrap()
                .base
                .id;
            let attempt = Ordinal::parse("2").unwrap();
            let resuming = |parked: VecDeque<(Actor, serde_json::Value)>| Slot::Resuming {
                mode: Default::default(),
                attempt: attempt.clone(),
                since: 0,
                old: None,
                conversation_id: conversation.into(),
                fork: false,
                cwd: "/".into(),
                prompt: None,
                starred: false,
                terminal_id: Some("fixture".into()),
                parked,
                done: tokio::sync::watch::channel(None).0,
            };
            let parked = VecDeque::from([(Actor::daemon(), ask.clone())]);
            let runtime = tokio::runtime::Handle::current();
            let answered = std::thread::scope(|scope| {
                let release = release;
                let asking = {
                    let (shared, id) = (Arc::clone(&shared), id.clone());
                    match case {
                        "finish_starting" => {
                            shared.mark_starting(&id, Ordinal::parse("1").unwrap());
                            if let Some(Slot::Starting { parked: gated, .. }) =
                                shared.runs().slot_mut(&id)
                            {
                                *gated = parked;
                            }
                            scope.spawn(move || {
                                let _in = runtime.enter();
                                crate::core::State::of(&shared)
                                    .finish_starting(&id, "1", |named| {
                                        crate::Run::fixture(Arc::new(|| 0), named)
                                    })
                                    .unwrap();
                            })
                        }
                        "finish_resuming" => {
                            shared.runs().put(&id, resuming(parked));
                            let ack = ack.clone();
                            scope.spawn(move || {
                                let _in = runtime.enter();
                                shared
                                    .observe(Actor::daemon(), &id, "2", Observation::Signal(ack))
                                    .unwrap();
                            })
                        }
                        _ => {
                            let mut waiting = parked;
                            waiting.push_back((Actor::daemon(), ack.clone()));
                            shared.runs().put(&id, resuming(waiting));
                            scope.spawn(move || {
                                let _in = runtime.enter();
                                crate::Shared::promote_parked_resume_ack(
                                    &crate::core::State::of(&shared),
                                    &id,
                                )
                            })
                        }
                    }
                };
                asked_of
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap_or_else(|_| panic!("{case}: no advice ask"));

                let asked = Instant::now();
                shared.tree().unwrap();
                let answered = asked.elapsed();

                release.send(()).unwrap();
                asking.join().unwrap();
                answered
            });
            assert!(
                answered < Duration::from_millis(50),
                "{case}: agent.tree took {answered:?} while advice was asked"
            );
            assert!(matches!(
                shared.runs().agent(&id),
                Some(Agent {
                    slot: Slot::Running(_),
                    ..
                })
            ));
        }
    }
}
