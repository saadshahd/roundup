use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use super::*;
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

fn composed(tool: &str, call: &Call) -> String {
    format!(
        "{tool} failed: {}\n\nFirst call input: {}",
        call.error, call.input
    )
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
        };
        let key = key_of(tool, &failure.code.to_string(), &failure.message);
        let text = composed(tool, &call);
        (key, call, text)
    }

    pub fn record_failed_call(
        &self,
        agent: &str,
        tool: &str,
        failure: &RpcError,
        input: &str,
    ) -> Result<bool, RpcError> {
        if self.names_removed_agent(tool, failure, input) {
            return Ok(true);
        }
        let (key, call, text) = self.failed_call(agent, tool, failure, input);
        let recorded = self
            .shared
            .rail()
            .feedback_record_now(&key, tool, &call, &text)?;
        if recorded {
            self.announce([agent.to_owned()].into());
        }
        Ok(recorded)
    }

    fn names_removed_agent(&self, tool: &str, failure: &RpcError, input: &str) -> bool {
        if tool != "message.send" || failure.code != code::NOT_FOUND {
            return false;
        }
        let Some(to) = serde_json::from_str::<serde_json::Value>(input)
            .ok()
            .and_then(|value| value.get("to")?.as_str().map(str::to_owned))
        else {
            return false;
        };
        let Some(id) = AgentId::parse(&to) else {
            return self.shared.rail().once_named(&to).unwrap_or(false);
        };
        if failure.message != format!("not found: actor {to}") {
            return false;
        }
        let rail = self.shared.rail();
        rail.last_id().is_ok_and(|last| id.get() <= last) && rail.node(id).is_err()
    }

    pub fn record_failed_call_when_free(
        &self,
        agent: &str,
        tool: &str,
        failure: &RpcError,
        input: &str,
    ) -> Result<(), RpcError> {
        if self.names_removed_agent(tool, failure, input) {
            return Ok(());
        }
        let (key, call, text) = self.failed_call(agent, tool, failure, input);
        self.shared
            .rail()
            .feedback_record(&key, tool, &call, &text)?;
        self.announce([agent.to_owned()].into());
        Ok(())
    }

    pub fn record_pending_calls(&self, pending: &[PendingCall]) -> Result<(), RpcError> {
        let mut agents = BTreeSet::new();
        {
            let mut rail = self.shared.rail();
            for pending in pending {
                let call = Call {
                    time: pending.time,
                    agent: pending.agent.clone(),
                    error: pending.error.clone(),
                    input: pending.input.clone(),
                };
                let key = key_of(&pending.tool, "", &pending.error);
                let text = composed(&pending.tool, &call);
                rail.feedback_record(&key, &pending.tool, &call, &text)?;
                agents.insert(pending.agent.clone());
            }
        }
        self.announce(agents);
        Ok(())
    }

    pub fn save_feedback_draft(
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
        self.shared.node(agent)?;
        let note = Note {
            time: self.stamp(),
            agent: agent.to_owned(),
            text: params.text,
        };
        let draft =
            self.shared
                .rail()
                .feedback_note(params.tool.as_deref(), params.issue, &note)?;
        self.announce([agent.to_owned()].into());
        Ok(Drafted { draft })
    }

    pub fn feedback_draft(&self, id: &str) -> Result<Option<Draft>, RpcError> {
        Ok(self.shared.rail().feedback_draft(id)?)
    }

    pub fn feedback_drafts(&self, agent: Option<&str>) -> Result<Vec<Draft>, RpcError> {
        Ok(self.shared.rail().feedback_drafts(agent)?)
    }

    pub fn discard_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let kept = self.shared.rail().feedback_remove(id)?;
        if let Some(kept) = kept {
            self.announce(Self::included(&kept.draft));
        }
        Ok(())
    }

    pub fn drop_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let kept = self
            .shared
            .rail()
            .feedback_remove(id)?
            .ok_or_else(|| RpcError::not_found(format!("feedback draft {id}")))?;
        let agents = Self::included(&kept.draft);
        self.shared.drafts.map().insert(id.to_owned(), kept);
        self.announce(agents);
        Ok(())
    }

    pub fn restore_feedback_draft(&self, id: &str) -> Result<(), RpcError> {
        let kept = self
            .shared
            .drafts
            .map()
            .remove(id)
            .ok_or_else(|| RpcError::not_found(format!("dropped feedback draft {id}")))?;
        if let Err(err) = self.shared.rail().feedback_restore(&kept) {
            self.shared.drafts.map().insert(id.to_owned(), kept);
            return Err(err.into());
        }
        self.announce(Self::included(&kept.draft));
        Ok(())
    }

    pub fn merge_feedback_drafts(&self, ids: &[String]) -> Result<Draft, RpcError> {
        let merged = self.shared.rail().feedback_merge(ids)?;
        self.announce(Self::included(&merged));
        Ok(merged)
    }

    fn included(draft: &Draft) -> BTreeSet<String> {
        draft
            .calls
            .iter()
            .map(|call| call.agent.clone())
            .chain(draft.notes.iter().map(|note| note.agent.clone()))
            .collect()
    }

    fn announce(&self, agents: BTreeSet<String>) {
        self.shared.announce_drafts(agents);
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
