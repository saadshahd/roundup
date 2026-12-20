//! H7200: a builder Job takes its caller's place on the Rail, and the caller ends once it runs.

use super::*;
use crate::context_fit;
use contracts::agent::Order;

/// Where the builder stands: under `parent`, ahead of the caller's row `before`.
pub(super) struct Takes {
    pub parent: Option<String>,
    pub before: Option<String>,
    /// PU2: the first prompt's `Details`, and the Role the picked-up Agent keeps.
    pub fresh: Option<Fresh>,
}

pub(super) struct Fresh {
    pub details: String,
    pub role: Option<contracts::agent::SpawnRole>,
}

pub type Started<'a> = &'a (dyn Fn(&RailNode, &str) + Send + Sync);

impl Agents {
    /// H7200a: start a Job for `order` whose first prompt names Pad `pad`, in the place of Agent
    /// `ctx.actor`. A Mode (A4452c) stays, so its builder starts as its own root Agent.
    pub async fn start_handoff(
        &self,
        ctx: &Ctx,
        order: Order,
        pad: &str,
        settled: &[String],
    ) -> Result<RailNode, RpcError> {
        let caller = self.shared.node(&ctx.actor.id)?;
        let mode = caller
            .mode_prompt()
            .is_some_and(|prompt| !prompt.trim().is_empty());
        let takes = Takes {
            parent: caller.parent.clone().filter(|_| !mode),
            before: (!mode).then(|| caller.id.clone()),
            fresh: None,
        };
        let base = format!(
            "Read Pad `{pad}` with `pad_read` first: it holds the detail this order leaves out."
        );
        let pin_len = self
            .shared
            .rail()
            .pin(crate::rail::agent_id(&caller.id)?)?
            .as_ref()
            .and_then(crate::order::pin_line)
            .map_or(0, |line| "\n\n".len() + line.len());
        let size = |details: &str| pin_len + crate::order::steer(&order, Some(details)).len();
        let limit = context_fit::MAX_BODY_BYTES;
        if size(&base) > limit {
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!(
                    "the first prompt of this order is {} bytes and the limit is {limit}: put the detail in the Pad `{pad}`, keep the order short",
                    size(&base)
                ),
            ));
        }
        let prompt = with_settled(&base, pad, settled, |details| size(details) <= limit);
        let params = serde_json::from_value(serde_json::json!({
            "cwd": self.project_dir(),
            "role": "job",
            "order": order,
            "prompt": prompt,
        }))
        .map_err(RpcError::internal)?;
        self.spawn_in(ctx, params, Some(&takes)).await
    }

    /// H7200b: end the Agent that handed off, once its builder runs and it has its reply. Its row
    /// goes with it (A32).
    pub async fn end_caller(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.shared.retire(actor, id).await
    }
}

const SETTLED_HEADING: &str = "\n\nThe Door's settled answers (decided; do not ask them again):";

fn with_settled(base: &str, pad: &str, entries: &[String], fits: impl Fn(&str) -> bool) -> String {
    if entries.is_empty() {
        return base.to_owned();
    }
    let omitted = format!("\n- (older answers are left out; Pad `{pad}` holds the detail)");
    let build = |kept: usize| {
        let mut text = format!("{base}{SETTLED_HEADING}");
        if kept < entries.len() {
            text.push_str(&omitted);
        }
        for entry in entries.iter().skip(entries.len() - kept) {
            text.push_str(entry);
        }
        text
    };
    (0..=entries.len())
        .rev()
        .map(build)
        .find(|text| fits(text))
        .unwrap_or_else(|| base.to_owned())
}

fn continues(name: &str) -> String {
    format!("Continues {name}")
        .chars()
        .take(crate::name::MAX_CHARS)
        .collect()
}

pub const UNREAD_HEADING: &str = "\n\nReplies the earlier Agent never read:";

pub const QUESTIONS_HEADING: &str =
    "\n\nQuestions the earlier Agent asked, with the answers it got:";

const FIRST_PROMPT_CUT_NOTE: usize = 160;

fn fit_note(text: &str, room: usize) -> String {
    fn split<'a>(text: &'a str, at: &str) -> (usize, &'a str) {
        text.find(at).map_or((text.len(), ""), |i| (i, &text[i..]))
    }
    let (questions_at, questions) = split(text, QUESTIONS_HEADING);
    let head = &text[..questions_at];
    let (unread_at, unread) = split(head, UNREAD_HEADING);
    let note = &head[..unread_at];
    let tail = |s: &str, keep: usize| {
        let mut end = keep.min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s[..end].to_owned()
    };
    let mut questions_text = questions.to_owned();
    if questions.len() > room {
        let mut lines: Vec<&str> = questions.split("\n- ").collect();
        let heading = lines.remove(0);
        let mut kept = String::new();
        for entry in lines.iter().rev() {
            if kept.len() + entry.len() + 3 + heading.len() > room {
                break;
            }
            kept = format!("\n- {entry}{kept}");
        }
        questions_text = if heading.len() > room {
            String::new()
        } else {
            format!("{heading}{kept}")
        };
    }
    let room = room.saturating_sub(questions_text.len());
    let unread_text = tail(unread, room);
    let room = room.saturating_sub(unread_text.len());
    format!("{}{unread_text}{questions_text}", tail(note, room))
}

/// PU2: the most of a pickup note the first prompt carries.
pub const NOTE_MAX: usize = 32 * 1024;

pub const NO_NOTE: &str = "The earlier Agent left no note";

pub fn missing_note(name: &str) -> String {
    format!("{NO_NOTE}; its Rail name is `{name}`.")
}

pub fn note_cut(pad: &str) -> String {
    format!("\n\n(The note is cut here; read Pad `{pad}` with `pad_read` for the rest.)")
}

/// PU1, PU5: the one message that asks Agent `id` for its pickup note.
pub fn note_ask(id: &str) -> String {
    format!(
        "Write your pickup note now: create or rewrite Pad `note-{id}`, in your Workstream, and no \
         other Pad. It has four sections, in this order: `Stopped at` (where you stopped), \
         `Next step` (the exact next step), `Open questions`, and `Decisions` (each decision with \
         why). Start each decision line with `settled` or `working`: mark it `settled` only when \
         the owner's own words in this conversation decided it, and `working` when you assumed it."
    )
}

/// PU6: the most of a saved conversation's text Haiku reads; the newest is kept.
const CONVERSATION_MAX: usize = 200 * 1024;

/// PU6: the user and assistant text of a conversation's records, one turn a block, newest last.
fn conversation_text(records: &[u8]) -> String {
    let mut turns = Vec::new();
    for line in records.split(|b| *b == b'\n') {
        let Ok(record) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        let who = match record.get("type").and_then(|t| t.as_str()) {
            Some(kind @ ("user" | "assistant")) => kind,
            _ => continue,
        };
        let content = record.get("message").and_then(|m| m.get("content"));
        let text = match content {
            Some(serde_json::Value::String(text)) => text.clone(),
            Some(serde_json::Value::Array(parts)) => parts
                .iter()
                .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        if !text.trim().is_empty() {
            turns.push(format!("{who}: {text}"));
        }
    }
    let all = turns.join("\n\n");
    let mut start = all.len().saturating_sub(CONVERSATION_MAX);
    while !all.is_char_boundary(start) {
        start += 1;
    }
    all.get(start..).unwrap_or_default().to_owned()
}

/// PU6: the note's text, every decision `working`: the model cannot know what the owner decided.
fn note_text(parts: &crate::claude_code::NoteParts) -> String {
    let list = |items: Vec<String>| match items.is_empty() {
        true => "none".to_owned(),
        false => items.join("\n"),
    };
    let questions = list(
        parts
            .open_questions
            .iter()
            .map(|q| format!("- {q}"))
            .collect(),
    );
    let decisions = list(
        parts
            .decisions
            .iter()
            .map(|d| format!("- working: {} (why: {})", d.text, d.why))
            .collect(),
    );
    format!(
        "## Stopped at\n{}\n\n## Next step\n{}\n\n## Open questions\n{questions}\n\n## Decisions\n{decisions}\n",
        parts.stopped_at, parts.next_step
    )
}

impl Agents {
    /// PU6: the pickup note of exited Agent `id`, written by Haiku from its saved conversation.
    /// A missing conversation, a failed call or an empty answer is an error and changes nothing.
    pub async fn note_from_conversation(&self, id: &str) -> Result<String, RpcError> {
        self.pickable(id)?;
        let Some((_, records)) = self.saved_conversation(id)? else {
            return Err(RpcError::not_found(format!(
                "{id} has no saved conversation to write a note from"
            )));
        };
        let text = conversation_text(&records);
        if text.is_empty() {
            return Err(RpcError::not_found(format!(
                "{id}'s saved conversation holds no text to write a note from"
            )));
        }
        let parts = self
            .launcher
            .note_call()
            .write(text.as_bytes())
            .await
            .map_err(|cause| RpcError::internal(format!("the note for {id}: {cause}")))?;
        Ok(note_text(&parts))
    }

    /// PU3: the time on the injected clock, in milliseconds.
    pub fn now(&self) -> i64 {
        (self.shared.clock)()
    }

    /// PU3: `id` is an Agent, not a Door, whose process runs.
    pub fn live_agent(&self, id: &str) -> bool {
        !self.is_door(id)
            && self
                .shared
                .node(id)
                .is_ok_and(|node| node.kind() == NodeKind::Agent)
            && self.running(id)
    }

    pub fn live_door(&self, id: &str) -> bool {
        self.is_door(id) && self.running(id)
    }

    fn running(&self, id: &str) -> bool {
        matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if !run.ended())
    }

    /// CC6: show Agent `id` on the Rail in Kind `error` with `reason`.
    pub fn show_error(&self, id: &str, reason: &str) {
        self.shared
            .show_ci_status(id, contracts::Kind::Error, reason);
    }

    /// PU2: `id` is an exited Agent that is not a Door.
    pub fn pickable(&self, id: &str) -> Result<RailNode, RpcError> {
        let node = self.shared.node(id)?;
        if self.is_door(id) || node.kind() != NodeKind::Agent {
            return Err(RpcError::conflict(format!(
                "{id} is a Door: nothing to pick up"
            )));
        }
        if matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if !run.ended()) {
            return Err(RpcError::conflict(format!(
                "{id} is running: nothing to pick up"
            )));
        }
        Ok(node)
    }

    /// PU2: start one Agent afresh from exited Agent `id`'s Work order, Role, Model, Effort and
    /// `note`, in its place; `id` is retired only once the new Agent runs.
    pub async fn start_pickup(
        &self,
        ctx: &Ctx,
        id: &str,
        pad: &str,
        note: &str,
        briefing: bool,
        started: Option<Started<'_>>,
    ) -> Result<RailNode, RpcError> {
        self.pickup(ctx, id, pad, note, briefing, false, started)
            .await
    }

    pub async fn start_reroute(
        &self,
        ctx: &Ctx,
        id: &str,
        pad: &str,
        note: &str,
        started: Option<Started<'_>>,
    ) -> Result<RailNode, RpcError> {
        self.pickup(ctx, id, pad, note, false, true, started).await
    }

    pub fn note_quota_exhausted(
        &self,
        id: &str,
        until: i64,
    ) -> Result<Option<(String, String)>, RpcError> {
        let node = self.shared.node(id)?;
        let (Some(engine), Some(model), Some(_)) =
            (node.engine(), node.model(), node.route_reason())
        else {
            return Ok(None);
        };
        let class = auto_route::WorkClass::Fix.name();
        let mut rail = self.shared.rail();
        rail.mark_exhausted(&engine, &model, until)?;
        rail.record_outcome(&engine, &model, class, false)?;
        Ok(Some((engine, model)))
    }

    #[allow(clippy::too_many_arguments)]
    async fn pickup(
        &self,
        ctx: &Ctx,
        id: &str,
        pad: &str,
        note: &str,
        briefing: bool,
        reroute: bool,
        started: Option<Started<'_>>,
    ) -> Result<RailNode, RpcError> {
        let node = self.pickable(id)?;
        let order = node.work();
        let role = self.shared.rail().role(crate::rail::agent_id(id)?)?;
        let (text, cut) = match note.char_indices().nth(NOTE_MAX) {
            Some((end, _)) => (&note[..end], true),
            None => (note, false),
        };
        let briefing = if briefing {
            "Make your first reply a briefing of 3 to 5 lines: where the earlier Agent stopped, \
             the next step, and the open questions and `working` decisions you need the owner for.\n\n"
        } else {
            ""
        };
        let missing = note.starts_with(NO_NOTE);
        let frame = |text: &str, cut: bool| {
            let marker = if missing {
                format!("\n\n(The earlier Agent's Rail name is `{}`.)", node.name)
            } else {
                note_cut(pad)
            };
            let text = if cut && !text.contains(&marker) {
                let at = [UNREAD_HEADING, QUESTIONS_HEADING]
                    .iter()
                    .filter_map(|heading| text.find(heading))
                    .min()
                    .unwrap_or(text.len());
                format!("{}{marker}{}", &text[..at], &text[at..])
            } else {
                text.to_owned()
            };
            format!(
                "You pick up work an earlier Agent stopped. Its note is Pad `{pad}`; keep it \
                 current by rewriting that Pad, and begin with the note's Next step.\n\n\
                 Each decision in the note is marked `settled` or `working`. In your first reply, \
                 confirm every `working` decision, and every one with no mark, with the owner. \
                 Never raise a `settled` decision again unless the owner does.\n\n{briefing}{text}"
            )
        };
        let pin_len = self
            .shared
            .rail()
            .pin(crate::rail::agent_id(id)?)?
            .as_ref()
            .and_then(crate::order::pin_line)
            .map_or(0, |line| "\n\n".len() + line.len());
        let mut details = frame(text, cut);
        let mut order = order;
        let wrapped = |order: &Option<Order>, details: &str| {
            pin_len
                + match order {
                    Some(order) => crate::order::steer(order, Some(details)).len(),
                    None => details.len(),
                }
        };
        let over = wrapped(&order, &details).saturating_sub(context_fit::MAX_BODY_BYTES);
        if over > 0 {
            let room = text.len().saturating_sub(over + FIRST_PROMPT_CUT_NOTE);
            details = frame(&fit_note(text, room), true);
            let over = wrapped(&order, &details).saturating_sub(context_fit::MAX_BODY_BYTES);
            if over > 0 {
                details = frame("", true);
                let over = wrapped(&order, &details).saturating_sub(context_fit::MAX_BODY_BYTES);
                if let Some(Order::Work { done, limits, .. }) = &mut order {
                    let mut over = over;
                    for text in done.iter_mut().chain(limits.iter_mut().rev()) {
                        let mut end = text.len().saturating_sub(over).max(1);
                        while !text.is_char_boundary(end) {
                            end += 1;
                        }
                        over = over.saturating_sub(text.len() - end);
                        text.truncate(end);
                    }
                }
            }
        }
        let takes = Takes {
            parent: node.parent.clone(),
            before: Some(node.id.clone()),
            fresh: order.is_some().then(|| Fresh {
                details: details.clone(),
                role,
            }),
        };
        let params = serde_json::from_value(serde_json::json!({
            "cwd": self.project_dir(),
            "parent": node.parent,
            "name": Some(continues(&node.name)),
            "order": order,
            "prompt": order.is_none().then_some(&details),
            "engine": reroute.then_some(models::AUTO),
            "model": node.model().filter(|_| !reroute),
            "effort": node.effort().filter(|_| !reroute),
        }))
        .map_err(RpcError::internal)?;
        let fresh = self.spawn_in(ctx, params, Some(&takes)).await?;
        if let Some(started) = started {
            started(&fresh, &details);
        }
        if let Err(err) = self
            .shared
            .wiring
            .hand_over_todos(ctx.actor.clone(), id.to_owned(), fresh.id.clone())
            .await
        {
            log::warn!(
                "agents: Todos of {id} not handed to {}: {}",
                fresh.id,
                err.message
            );
        }
        self.shared.retire(Actor::user(), id).await?;
        Ok(fresh)
    }
}
