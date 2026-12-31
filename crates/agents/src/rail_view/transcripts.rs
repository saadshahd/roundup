//! Reading an Agent's transcript, and reading it again when it changes.
use super::*;

impl Shared {
    pub(super) fn keep_transcript(&self, id: &str, conversation: &str, cwd: &Path) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (me, id, conversation, cwd) = (
            self.me.clone(),
            id.to_owned(),
            conversation.to_owned(),
            cwd.to_path_buf(),
        );
        runtime.spawn_blocking(move || {
            let Some(shared) = me.upgrade() else {
                return;
            };
            let mut moved = shared.read_transcript(&id, &conversation, &cwd);
            let Some(key) = AgentId::parse(&id) else {
                return;
            };
            let watch = {
                let runs = shared.runs();
                runs.get(&key)
                    .and_then(|agent| agent.facts.transcript.as_ref())
                    .filter(|transcript| transcript.watch.is_none())
                    .map(|transcript| transcript.read.clone())
            };
            if let Some(read) = watch {
                let (me, watched, conversation_at, cwd_at) = (
                    shared.me.clone(),
                    id.clone(),
                    conversation.clone(),
                    cwd.clone(),
                );
                let handle = shared.rail_view.launcher.watch_transcript(&read, move || {
                    if let Some(shared) = me.upgrade()
                        && shared.read_transcript(&watched, &conversation_at, &cwd_at)
                    {
                        shared.bus.emit(Actor::daemon(), EventData::RailChanged);
                    }
                });
                if let Some(agent) = shared.runs().get_mut(&key)
                    && let Some(transcript) = agent.facts.transcript.as_mut()
                    && transcript.conversation == conversation
                {
                    transcript.watch = handle;
                }
                moved |= shared.read_transcript(&id, &conversation, &cwd);
            }
            if moved {
                shared.bus.emit(Actor::daemon(), EventData::RailChanged);
            }
        });
    }

    pub(super) fn read_transcript(&self, id: &str, conversation: &str, cwd: &Path) -> bool {
        let Some(key) = AgentId::parse(id) else {
            return false;
        };
        let mut work = {
            let mut runs = self.runs();
            let agent = runs.entry(key).or_insert_with(|| Agent {
                slot: Slot::Gone,
                facts: crate::agent::Facts::default(),
            });
            let transcript = agent.facts.transcript.get_or_insert_with(|| {
                crate::claude_code::overview_cache::Transcript::new(conversation)
            });
            if transcript.conversation != conversation {
                *transcript = crate::claude_code::overview_cache::Transcript::new(conversation);
            }
            if transcript.reading {
                transcript.dirty = true;
                return false;
            }
            transcript.reading = true;
            transcript.dirty = false;
            transcript.read.clone()
        };
        let mut moved = false;
        loop {
            moved |= self.rail_view.launcher.refresh_transcript(
                &mut work,
                cwd,
                conversation,
                crate::claude_code::overview_cache::LOOKUP_RETRY,
            );
            let mut runs = self.runs();
            let Some(transcript) = runs
                .get_mut(&key)
                .and_then(|agent| agent.facts.transcript.as_mut())
                .filter(|transcript| transcript.conversation == conversation)
            else {
                return moved;
            };
            transcript.read = work.clone();
            if std::mem::take(&mut transcript.dirty) {
                continue;
            }
            transcript.reading = false;
            return moved;
        }
    }
}
