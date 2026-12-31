//! Reading an Agent's transcript, and reading it again when it changes.
use super::*;

impl Shared {
    pub(super) fn keep_transcript(&self, id: &str, conversation: &str, cwd: &Path) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (me, id, conversation, cwd, runtime_at) = (
            self.me.clone(),
            id.to_owned(),
            conversation.to_owned(),
            cwd.to_path_buf(),
            runtime.clone(),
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
                    let Some(shared) = me.upgrade() else {
                        return;
                    };
                    let Some(work) = shared.claim_transcript_read(&watched, &conversation_at)
                    else {
                        return;
                    };
                    let (watched, conversation_at, cwd_at) =
                        (watched.clone(), conversation_at.clone(), cwd_at.clone());
                    runtime_at.spawn_blocking(move || {
                        if shared.finish_transcript_read(&watched, &conversation_at, &cwd_at, work)
                        {
                            shared.bus.emit(Actor::daemon(), EventData::RailChanged);
                        }
                    });
                });
                if let Some(agent) = shared.runs().unmarked().get_mut(&key)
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

    fn claim_transcript_read(
        &self,
        id: &str,
        conversation: &str,
    ) -> Option<crate::claude_code::overview_cache::Parsed> {
        let key = AgentId::parse(id)?;
        let mut runs = self.runs();
        let agent = runs.unmarked().entry(key).or_insert_with(|| Agent {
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
            return None;
        }
        transcript.reading = true;
        transcript.dirty = false;
        Some(transcript.read.clone())
    }

    fn finish_transcript_read(
        &self,
        id: &str,
        conversation: &str,
        cwd: &Path,
        mut work: crate::claude_code::overview_cache::Parsed,
    ) -> bool {
        let Some(key) = AgentId::parse(id) else {
            return false;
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
            if moved {
                self.rail_view.touch();
            }
            let Some(transcript) = runs
                .unmarked()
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

    pub(super) fn read_transcript(&self, id: &str, conversation: &str, cwd: &Path) -> bool {
        let Some(work) = self.claim_transcript_read(id, conversation) else {
            return false;
        };
        self.finish_transcript_read(id, conversation, cwd, work)
    }
}
