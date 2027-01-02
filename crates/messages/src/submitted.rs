use std::io::{BufRead, BufReader, Seek, SeekFrom};

use contracts::message::TranscriptEnd;

use super::*;

const ENOUGH: usize = 200;

pub(crate) const RETRY: std::time::Duration = std::time::Duration::from_secs(60);

pub(crate) const QUEUE_WAITS: &str = "[from rupd]\nYour last run ended before you read a Message that waits in \
your queue. You get it next, so there is nothing to do for this line.";

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same(submitted: &str, body: &str) -> bool {
    submitted == body || submitted.len() >= ENOUGH && body.starts_with(submitted)
}

fn instructed(prompt: &str) -> &str {
    let text = prompt
        .strip_prefix(agents::claude_code::LEAD_IN)
        .unwrap_or(prompt);
    text.strip_prefix("<pasted_content ")
        .and_then(|paste| paste.split_once('>'))
        .map_or(text, |(_, paste)| {
            paste.strip_suffix("</pasted_content>").unwrap_or(paste)
        })
}

fn holds(prompt: &str, body: &str, by_hand: bool) -> bool {
    if by_hand {
        return same(instructed(prompt), body);
    }
    prompt.match_indices("[from ").any(|(at, _)| {
        prompt
            .get(at..)
            .and_then(|piece| piece.split_once("] "))
            .is_some_and(|(_, rest)| {
                same(rest, body)
                    || rest
                        .strip_prefix(body)
                        .is_some_and(|after| after.trim_start().starts_with(['[', '<']))
            })
    })
}

impl Messages {
    pub async fn record_typed_prompt(
        &self,
        from: &Actor,
        agent: &str,
        text: &str,
    ) -> Result<(), Error> {
        let Some(node) = self.resolve_receiver(agent).await? else {
            return Ok(());
        };
        let at = crate::delivery::binding(&node);
        if let Ok(_delivery) = self.inner.delivery.try_write() {
            submit_left(&self.inner, agent, at).await?;
        }
        let end = match self.inner.inbox.get() {
            Some(inbox) => inbox.transcript_end(agent).await,
            None => None,
        };
        self.store()?
            .record_typed_prompt(from, agent, text, (self.inner.clock)(), at, end.as_ref())
    }

    pub fn forget_typed_prompt(&self, from: &Actor, agent: &str, text: &str) {
        let forgotten = lock(&self.inner.store).forget_typed_prompt(from, agent, text);
        if let Err(err) = forgotten {
            log_failure("forget_typed_prompt", &err.to_string());
        }
    }

    pub fn answer_typed_prompt(&self, from: &Actor, agent: &str, text: &str) {
        let answered = lock(&self.inner.store).answer_typed_prompt(from, agent, text);
        if let Err(err) = answered {
            log_failure("answer_typed_prompt", &err.to_string());
        }
    }

    pub fn recovered_prompt(
        &self,
        from: &Actor,
        agent: &str,
        text: &str,
    ) -> Result<Option<Message>, Error> {
        if self.inner.opened.elapsed() >= RETRY {
            return Ok(None);
        }
        let mut recovered = lock(&self.inner.recovered);
        for (nth, id) in recovered.iter().enumerate() {
            let found = lock(&self.inner.store).get(*id)?;
            if let Some(earlier) = found.filter(|earlier| {
                (earlier.from.kind, earlier.from.id.as_str()) == (from.kind, from.id.as_str())
                    && earlier.to == agent
                    && earlier.body == text
            }) {
                recovered.remove(nth);
                return Ok(Some(earlier));
            }
        }
        Ok(None)
    }

    pub async fn confirm_submitted(&self, agent: &str, prompt: &str) {
        let inner = &self.inner;
        let Some(inbox) = inner.inbox.get() else {
            return;
        };
        let has_inbox = inbox.has_inbox(agent).await;
        let over = load_rail_nodes(inner).await.is_ok_and(|nodes| {
            nodes
                .iter()
                .any(|node| node.id == agent && crate::delivery::ended(node))
        });
        let taken = submitted(inner, agent, &squash(prompt), has_inbox, over);
        match taken {
            Ok(notes) if !notes.is_empty() => {
                let ids: Vec<u32> = notes.iter().map(|note| note.id).collect();
                note_inbox::landed(inner, inbox.as_ref(), agent, &notes, &ids).await;
                inner.work.notify_one();
            }
            Ok(_) => {}
            Err(err) => log_failure("confirm_submitted", &err.to_string()),
        }
    }
}

fn submitted(
    inner: &Inner,
    agent: &str,
    prompt: &str,
    has_inbox: bool,
    over: bool,
) -> Result<Vec<Message>, Error> {
    let store = lock(&inner.store);
    for body in store.typed_prompts(agent)? {
        if same(instructed(prompt), &squash(&body)) {
            store.take_typed_prompt(agent, &body)?;
        }
    }
    let pending = store.list_pending_to(agent)?;
    let payloads = store.payloads(&pending)?;
    let looked_up: Vec<u32> = if over {
        store.typed_after(agent)?.iter().map(|it| it.id).collect()
    } else {
        Vec::new()
    };
    let typing = lock(&inner.typing);
    let mut taken = Vec::new();
    for (note, body) in pending.iter().zip(pushes::bodies_of(&pending, &payloads)) {
        let by_hand = store.typed_by_hand(note.id)?;
        if !typing.contains(&note.id)
            && !looked_up.contains(&note.id)
            && if has_inbox {
                by_hand
            } else {
                store.in_flight(note.id)?
            }
            && !body.is_empty()
            && holds(
                prompt,
                &squash(&note_inbox::quote_header_lines(&body)),
                by_hand,
            )
        {
            taken.push(note.clone());
        }
    }
    Ok(taken)
}

pub(crate) async fn settle_answered(inner: &Inner, to: Option<(&str, i64)>) -> Result<(), Error> {
    let answered = lock(&inner.store).answered(to)?;
    for prompt in answered {
        let kept = conversation_holds(prompt.end, squash(&prompt.body), true).await?;
        let mut store = lock(&inner.store);
        if kept {
            store.forget_typed_prompt(&prompt.from, &prompt.to, &prompt.body)?;
            continue;
        }
        let binding = to.map_or(prompt.binding, |(_, attempt)| (attempt, 0));
        store.atomically(|store| {
            let (from, at) = (&prompt.from, prompt.at);
            let id = store.hold_typed_prompt(from, &prompt.to, &prompt.body, at, binding)?;
            to.map_or(Ok(false), |_| store.resend(id))
        })?;
    }
    Ok(())
}

pub(crate) async fn settle_written_down(inner: &Inner, agent: &str) -> Result<(), Error> {
    let typed: Vec<store::TypedAfter> = {
        let store = lock(&inner.store);
        let typing = lock(&inner.typing);
        store
            .typed_after(agent)?
            .into_iter()
            .filter(|typed| !typing.contains(&typed.id) && !flight::is_owed(inner, agent, typed.id))
            .collect()
    };
    let Some(inbox) = inner.inbox.get().filter(|_| !typed.is_empty()) else {
        return Ok(());
    };
    let notes = lock(&inner.store).list_pending_to(agent)?;
    for typed in typed {
        let id = typed.id;
        if wrote_down(inner, &notes, id, typed.end, typed.by_hand).await? {
            note_inbox::landed(inner, inbox.as_ref(), agent, &notes, &[id]).await;
        }
    }
    Ok(())
}

pub(crate) async fn wrote_down(
    inner: &Inner,
    notes: &[Message],
    id: u32,
    end: TranscriptEnd,
    by_hand: bool,
) -> Result<bool, Error> {
    let payloads = lock(&inner.store).payloads(notes)?;
    let Some(body) = notes
        .iter()
        .zip(pushes::bodies_of(notes, &payloads))
        .find_map(|(note, body)| (note.id == id).then_some(body))
    else {
        return Ok(false);
    };
    let body = squash(&note_inbox::quote_header_lines(&body));
    conversation_holds(end, body, by_hand).await
}

async fn conversation_holds(
    end: TranscriptEnd,
    body: String,
    by_hand: bool,
) -> Result<bool, Error> {
    let path = end.path.clone();
    let read = agents::lane::unlaned()
        .blocking(move || later_lines_hold(&end, &body, by_hand))
        .await;
    Ok(read.unwrap_or_else(|err| {
        log::warn!("messages: the conversation {path} cannot be read: {err}");
        false
    }))
}

fn later_lines_hold(end: &TranscriptEnd, body: &str, by_hand: bool) -> std::io::Result<bool> {
    let mut file = std::fs::File::open(&end.path)?;
    file.seek(SeekFrom::Start(u64::try_from(end.bytes).unwrap_or(0)))?;
    for line in BufReader::new(file).split(b'\n') {
        if serde_json::from_slice(&line?).is_ok_and(|line| any_text(&line, body, by_hand)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn any_text(value: &Value, body: &str, by_hand: bool) -> bool {
    match value {
        Value::String(text) => {
            let text = squash(text);
            holds(&text, body, false)
                || by_hand
                    && text.starts_with(agents::claude_code::LEAD_IN)
                    && holds(&text, body, true)
        }
        Value::Array(items) => items.iter().any(|item| any_text(item, body, by_hand)),
        Value::Object(fields) => fields.values().any(|field| any_text(field, body, by_hand)),
        _ => false,
    }
}

pub(crate) async fn left_unsubmitted(
    inner: &Inner,
    agent: &str,
    at: store::Binding,
) -> Result<Vec<u32>, Error> {
    let Some(inbox) = inner.inbox.get() else {
        return Ok(Vec::new());
    };
    let has_inbox = inbox.has_inbox(agent).await;
    let mut left = Vec::new();
    let store = lock(&inner.store);
    for m in store.list_pending_to(agent)? {
        if store.bound(m.id)?.0 == at.0
            && if has_inbox {
                store.typed_by_hand(m.id)?
            } else {
                store.in_flight(m.id)?
            }
            && store.handed(m.id)?.is_none()
            && !lock(&inner.typing).contains(&m.id)
            && !flight::is_owed(inner, agent, m.id)
            && failure::owes_enter(inner, agent, at, m.id)
        {
            left.push(m.id);
        }
    }
    Ok(left)
}

pub(crate) async fn submit_left(
    inner: &Inner,
    agent: &str,
    at: store::Binding,
) -> Result<(), Error> {
    let left = left_unsubmitted(inner, agent, at).await?;
    let Some(inbox) = inner.inbox.get().filter(|_| !left.is_empty()) else {
        return Ok(());
    };
    match inbox.enter(agent).await {
        Ok(()) => failure::entered(inner, &left),
        Err(agents::PromptError::Wait { wait, .. }) => {
            failure::hold(inner, &left, Some(failure::DRAFT_OPEN));
            if wait == agents::Wait::Draft {
                failure::record(inner, agent, failure::DRAFT_OPEN);
            }
        }
        Err(_) => failure::hold(inner, &left, Some(failure::RECEIVER_BUSY)),
    }
    Ok(())
}

pub(crate) async fn wake_queue(inner: &Inner, agent: &str, at: store::Binding) {
    let Some(inbox) = inner.inbox.get() else {
        return;
    };
    if lock(&inner.queued).get(agent) == Some(&at) || !inbox.queue_waits(agent).await {
        return;
    }
    match inbox.prompt(agent, QUEUE_WAITS).await {
        Ok(()) | Err(agents::PromptError::NotAccepted { .. }) => {
            lock(&inner.queued).insert(agent.to_owned(), at);
        }
        Err(err) => log::warn!("messages: the queue of {agent} still waits: {err}"),
    }
}
