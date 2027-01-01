use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

use super::*;
use crate::core::here;
use crate::rail::Kept;
use contracts::event::EventData;
use contracts::feedback::{Call, Draft, DraftParams, Drafted, Note, PendingCall};

#[derive(Default)]
pub(crate) struct Drafts(Mutex<HashMap<String, Kept>>);

impl Drafts {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Kept>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

const INPUT_CAP: usize = 16 * 1024;

struct Capped {
    kept: Vec<u8>,
    full: bool,
}

impl std::io::Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let room = INPUT_CAP.saturating_sub(self.kept.len());
        if bytes.len() > room {
            self.kept
                .extend_from_slice(bytes.get(..room).unwrap_or_default());
            self.full = true;
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.kept.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn call_input(params: &serde_json::Value) -> String {
    let mut capped = Capped {
        kept: Vec::new(),
        full: false,
    };
    let _ = serde_json::to_writer(&mut capped, params);
    let kept = String::from_utf8_lossy(&capped.kept).into_owned();
    if capped.full {
        format!("{kept}… more bytes")
    } else {
        kept
    }
}

pub fn error_shape(message: &str) -> String {
    let mut out = String::new();
    let mut previous = ' ';
    let mut chars = message.chars();
    while let Some(c) = chars.next() {
        let closing = match c {
            '"' | '`' => Some(c),
            '\'' if !previous.is_alphanumeric() => Some(c),
            '\u{2018}' => Some('\u{2019}'),
            '\u{201c}' => Some('\u{201d}'),
            _ => None,
        };
        if let Some(closing) = closing {
            let rest = chars.as_str();
            if let Some(at) = rest.find(closing) {
                chars = rest
                    .get(at + closing.len_utf8()..)
                    .unwrap_or_default()
                    .chars();
                previous = ' ';
                continue;
            }
        }
        if !c.is_ascii_digit() {
            out.push(c);
            previous = c;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn key_of(tool: &str, code: &str, message: &str) -> String {
    format!("{tool}\u{1f}{code}\u{1f}{}", error_shape(message))
}

fn pending_head(error: &str) -> &str {
    error.split_once(": ").map_or(error, |(head, _)| head)
}

fn composed(tool: &str, call: &Call) -> String {
    format!(
        "{tool} failed: {}\n\nFirst call input: {}",
        call.error, call.input
    )
}

fn agent_engine_model(
    state: &crate::core::State<'_>,
    agent: &str,
) -> (Option<String>, Option<String>) {
    let Ok(id) = crate::rail::agent_id(agent) else {
        return (None, None);
    };
    match state.rail().node(id) {
        Ok(node) => (node.engine(), node.model()),
        Err(_) => (None, None),
    }
}

impl Agents {
    fn stamp(&self) -> u64 {
        u64::try_from(self.now()).unwrap_or_default()
    }

    fn failed_call(
        &self,
        agent: &str,
        tool: &str,
        failure: &RpcError,
        input: &str,
    ) -> (String, Call, String) {
        let call = Call {
            time: self.stamp(),
            agent: agent.to_owned(),
            error: failure.to_string(),
            input: input.to_owned(),
            engine: None,
            model: None,
        };
        let key = key_of(tool, &failure.code.to_string(), &failure.message);
        let text = composed(tool, &call);
        (key, call, text)
    }

    pub async fn record_failed_call(
        &self,
        agent: &str,
        tool: &str,
        failure: &RpcError,
        input: &str,
    ) -> Result<bool, RpcError> {
        let (key, mut call, text) = self.failed_call(agent, tool, failure, input);
        let (agent, tool) = (agent.to_owned(), tool.to_owned());
        self.shared
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                let (engine, model) = agent_engine_model(state, &agent);
                call.engine = engine;
                call.model = model;
                let recorded = state
                    .rail()
                    .feedback_record_now(&key, &tool, &call, &text)?;
                if recorded {
                    state.shared().announce_drafts([agent].into());
                }
                Ok(recorded)
            })
            .await
    }

    pub async fn names_removed_agent(&self, text: &str) -> bool {
        let text = text.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let Some(id) = AgentId::parse(&text) else {
                    let name = text.strip_prefix("name:").unwrap_or(&text);
                    return state.rail().once_named(name).unwrap_or(false);
                };
                let rail = state.rail();
                rail.last_id().is_ok_and(|last| id.get() <= last) && rail.node(id).is_err()
            })
            .await
    }

    pub async fn names_agent_on_rail(&self, text: &str) -> bool {
        let text = text.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                AgentId::parse(&text).is_some_and(|id| {
                    state
                        .rail()
                        .node(id)
                        .is_ok_and(|node| node.kind() == NodeKind::Agent)
                })
            })
            .await
    }

    pub async fn record_failed_call_when_free(
        &self,
        agent: &str,
        tool: &str,
        failure: &RpcError,
        input: &str,
    ) -> Result<(), RpcError> {
        let (key, mut call, text) = self.failed_call(agent, tool, failure, input);
        let (tool, agent) = (tool.to_owned(), agent.to_owned());
        self.shared
            .on_state(here!(), move |state| {
                let (engine, model) = agent_engine_model(state, &agent);
                call.engine = engine;
                call.model = model;
                state.rail().feedback_record(&key, &tool, &call, &text)?;
                state.shared().announce_drafts([agent].into());
                Ok(())
            })
            .await
    }

    pub async fn record_pending_calls(&self, pending: &[PendingCall]) -> Result<(), RpcError> {
        let pending = pending.to_vec();
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let mut agents = BTreeSet::new();
                let mut causes: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for pending in &pending {
                    let key = key_of(&pending.tool, "", pending_head(&pending.error));
                    if let Some((_, cause)) = pending.error.split_once(": ") {
                        let known = causes.entry(key).or_default();
                        if !known.iter().any(|seen| seen == cause) {
                            known.push(cause.to_owned());
                        }
                    }
                }
                let found: Vec<_> = pending
                    .iter()
                    .map(|pending| agent_engine_model(state, &pending.agent))
                    .collect();
                {
                    let mut rail = state.rail();
                    for (pending, (engine, model)) in pending.iter().zip(found) {
                        let call = Call {
                            time: pending.time,
                            agent: pending.agent.clone(),
                            error: pending.error.clone(),
                            input: pending.input.clone(),
                            engine: pending.engine.clone().or(engine),
                            model: pending.model.clone().or(model),
                        };
                        let key = key_of(&pending.tool, "", pending_head(&pending.error));
                        let lines: String = causes
                            .get(&key)
                            .into_iter()
                            .flatten()
                            .map(|cause| format!("\nCause: {cause}"))
                            .collect();
                        let text = format!(
                            "{} failed: {}{lines}\n\nFirst call input: {}",
                            pending.tool,
                            pending_head(&pending.error),
                            call.input
                        );
                        rail.feedback_record(&key, &pending.tool, &call, &text)?;
                        agents.insert(pending.agent.clone());
                    }
                }
                state.shared().announce_drafts(agents);
                Ok(())
            })
            .await
    }

    pub async fn save_feedback_draft(
        &self,
        agent: &str,
        params: DraftParams,
    ) -> Result<Drafted, RpcError> {
        if params.text.trim().is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "text must not be blank",
            ));
        }
        let mut note = Note {
            time: self.stamp(),
            agent: agent.to_owned(),
            text: params.text,
            engine: None,
            model: None,
        };
        let (tool, issue) = (params.tool, params.issue);
        let agent = agent.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<Drafted, RpcError> {
                let node = state.shared().node(&agent)?;
                note.engine = node.engine();
                note.model = node.model();
                let draft = state.rail().feedback_note(tool.as_deref(), issue, &note)?;
                state.shared().announce_drafts([agent].into());
                Ok(Drafted { draft })
            })
            .await
    }

    pub async fn feedback_draft(&self, id: &str) -> Result<Option<Draft>, RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                Ok(state.rail().feedback_draft(&id)?)
            })
            .await
    }

    pub async fn feedback_drafts(&self, agent: Option<&str>) -> Result<Vec<Draft>, RpcError> {
        let agent = agent.map(str::to_owned);
        self.shared
            .on_state(here!(), move |state| {
                Ok(state.rail().feedback_drafts(agent.as_deref())?)
            })
            .await
    }

    pub async fn discard_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let kept = state.rail().feedback_remove(&id)?;
                if let Some(kept) = kept {
                    state.shared().announce_drafts(Self::included(&kept.draft));
                }
                Ok(())
            })
            .await
    }

    pub async fn drop_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let kept = state
                    .rail()
                    .feedback_remove(&id)?
                    .ok_or_else(|| RpcError::not_found(format!("feedback draft {id}")))?;
                let agents = Self::included(&kept.draft);
                state.shared().drafts.map().insert(id, kept);
                state.shared().announce_drafts(agents);
                Ok(())
            })
            .await
    }

    pub async fn restore_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let kept =
                    state.shared().drafts.map().remove(&id).ok_or_else(|| {
                        RpcError::not_found(format!("dropped feedback draft {id}"))
                    })?;
                if let Err(err) = state.rail().feedback_restore(&kept) {
                    state.shared().drafts.map().insert(id, kept);
                    return Err(err.into());
                }
                state.shared().announce_drafts(Self::included(&kept.draft));
                Ok(())
            })
            .await
    }

    pub async fn merge_feedback_drafts(&self, ids: &[String]) -> Result<Draft, RpcError> {
        let ids = ids.to_vec();
        self.shared
            .on_state(here!(), move |state| -> Result<Draft, RpcError> {
                let merged = state.rail().feedback_merge(&ids)?;
                state.shared().announce_drafts(Self::included(&merged));
                Ok(merged)
            })
            .await
    }

    fn included(draft: &Draft) -> BTreeSet<String> {
        draft
            .calls
            .iter()
            .map(|call| call.agent.clone())
            .chain(draft.notes.iter().map(|note| note.agent.clone()))
            .collect()
    }
}

impl Shared {
    pub(crate) fn announce_drafts(&self, agents: BTreeSet<String>) {
        for agent in agents {
            if crate::rail::agent_id(&agent).is_err() {
                continue;
            }
            let drafts = self.rail().feedback_ids_of(&agent).unwrap_or_default();
            self.bus.emit(
                Actor::daemon(),
                EventData::FeedbackDrafted { agent, drafts },
            );
        }
        self.bus.emit(Actor::daemon(), EventData::RailChanged);
    }
}
