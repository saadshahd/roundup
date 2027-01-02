use super::*;
use crate::context_fit;
use crate::core::here;
use contracts::agent::Order;

pub(super) struct Takes {
    pub parent: Option<String>,
    pub before: Option<String>,
    pub fresh: Option<Fresh>,
    pub inherits: Option<String>,
}

pub(super) struct Fresh {
    pub details: Option<String>,
    pub role: Option<contracts::agent::SpawnRole>,
}

pub type Started<'a> = &'a (dyn Fn(&RailNode, &str) + Send + Sync);

impl Agents {
    pub async fn start_handoff(
        &self,
        ctx: &Ctx,
        order: Order,
        pad: &str,
        settled: &[String],
    ) -> Result<RailNode, RpcError> {
        let order = crate::valid_explicit_order(order)?;
        let caller = self.shared.node_on_core(&ctx.actor.id).await?;
        let mode = caller
            .mode_prompt()
            .is_some_and(|prompt| !prompt.trim().is_empty());
        let takes = Takes {
            parent: caller.parent.clone().filter(|_| !mode),
            before: (!mode).then(|| caller.id.clone()),
            fresh: None,
            inherits: None,
        };
        let base = format!(
            "Read Pad `{pad}` with `pad_read` first: it holds the detail this order leaves out."
        );
        let caller_id = caller.id.clone();
        let pin_len = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                Ok(state
                    .rail()
                    .pin(crate::rail::agent_id(&caller_id)?)?
                    .as_ref()
                    .and_then(crate::order::pin_line)
                    .map_or(0, |line| "\n\n".len() + line.len()))
            })
            .await?
            + crate::rail::hint_reserve();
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

fn frame_pickup(
    pad: &str,
    name: &str,
    brief: bool,
    briefing: &str,
    text: &str,
    cut: bool,
) -> String {
    let marker = if brief {
        brief_cut(name)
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
    let intro = if brief {
        format!(
            "You pick up work an earlier Agent stopped. It left no note, so roundup built \
             the brief below from its state. Write your own note as Pad `{pad}` and keep it \
             current, and begin with what the brief shows is still open.\n\n"
        )
    } else {
        format!(
            "You pick up work an earlier Agent stopped. Its note is Pad `{pad}`; keep it \
             current by rewriting that Pad, and begin with the note's Next step.\n\n"
        )
    };
    format!(
        "{intro}Each decision in the note is marked `settled` or `working`. In your first reply, \
         confirm every `working` decision, and every one with no mark, with the owner. \
         Never raise a `settled` decision again unless the owner does.\n\n{briefing}{text}"
    )
}

pub fn switch_prompt(pad: &str, name: &str, note: &str) -> String {
    let brief = note.starts_with(BRIEF_HEAD);
    let room = NOTE_MAX.saturating_sub(frame_pickup(pad, name, brief, "", "", true).len());
    let cut = note.len() > room;
    let text = if cut {
        fit_note(note, room)
    } else {
        note.to_owned()
    };
    frame_pickup(pad, name, brief, "", &text, cut)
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

pub const NOTE_MAX: usize = 32 * 1024;

pub fn note_cut(pad: &str) -> String {
    format!("\n\n(The note is cut here; read Pad `{pad}` with `pad_read` for the rest.)")
}

pub fn note_ask(id: &str) -> String {
    format!(
        "Write your pickup note now: create or rewrite Pad `note-{id}`, in your Workstream, and no \
         other Pad. It has four sections, in this order: `Stopped at` (where you stopped), \
         `Next step` (the exact next step), `Open questions`, and `Decisions` (each decision with \
         why). Start each decision line with `settled` or `working`: mark it `settled` only when \
         the owner's own words in this conversation decided it, and `working` when you assumed it."
    )
}

pub struct Brief<'a> {
    pub order: Option<&'a Order>,
    pub todos: &'a [(u32, String)],
    pub pads: &'a [(String, String)],
    pub changed: Option<&'a str>,
    pub unread: &'a [(u32, String)],
}

enum Line {
    Plain,
    Todo(u32),
    Pad,
    Changed,
    Message(u32),
}

fn clip(text: &str, room: usize) -> &str {
    let mut end = room.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn named(prefix: &str, ids: &[u32]) -> Option<String> {
    const SHOWN: usize = 20;
    (!ids.is_empty()).then(|| {
        let list: Vec<String> = ids.iter().take(SHOWN).map(|id| format!("#{id}")).collect();
        let more = ids.len().saturating_sub(SHOWN);
        match more {
            0 => format!("{prefix} {}", list.join(", ")),
            more => format!("{prefix} {} and {more} more", list.join(", ")),
        }
    })
}

pub const BRIEF_HEAD: &str = "# Brief built from roundup's state\n\n";

fn brief_cut(name: &str) -> String {
    format!(
        "\n\n(The brief is cut here; the Todo store, the Message store, `pad_list` and `git diff --stat` in its worktree hold the rest. The earlier Agent's Rail name is `{name}`.)"
    )
}

pub fn brief_text(brief: &Brief<'_>) -> String {
    const ROOM: usize = 768;
    let mut items: Vec<(&str, Line, String)> = Vec::new();
    if let Some(Order::Work {
        title,
        ask,
        done,
        limits,
    }) = brief.order
    {
        if let Some(title) = title {
            items.push(("Work order", Line::Plain, format!("Title: {title}")));
        }
        items.push(("Work order", Line::Plain, format!("Ask: {ask}")));
        if let Some(done) = done {
            items.push(("Work order", Line::Plain, format!("Done: {done}")));
        }
        for limit in limits {
            items.push(("Work order", Line::Plain, format!("Limit: {limit}")));
        }
    }
    for (id, title) in brief.todos {
        items.push(("Todos", Line::Todo(*id), format!("- #{id} {title}")));
    }
    for (name, home) in brief.pads {
        items.push(("Pads", Line::Pad, format!("- `{name}` ({home})")));
    }
    if let Some(changed) = brief.changed {
        for line in changed.lines() {
            items.push(("Changed files", Line::Changed, line.to_owned()));
        }
    }
    for (id, entry) in brief.unread {
        items.push(("Unread Messages", Line::Message(*id), entry.clone()));
    }
    let budget = NOTE_MAX - ROOM;
    let mut text = String::from(BRIEF_HEAD);
    let mut section = "";
    let mut shown = items.len();
    let mut clipped = false;
    for (at, (head, kind, line)) in items.iter().enumerate() {
        let title = if *head == section {
            String::new()
        } else {
            format!("{}## {head}\n", if section.is_empty() { "" } else { "\n" })
        };
        let need = title.len() + line.len() + 1;
        if text.len() + need > budget {
            let room = budget.saturating_sub(text.len() + title.len() + 1);
            if section.is_empty() || section != *head || matches!(kind, Line::Plain) {
                text.push_str(&title);
                text.push_str(clip(line, room));
                text.push('\n');
                clipped = true;
                shown = at + 1;
            } else {
                shown = at;
            }
            break;
        }
        text.push_str(&title);
        text.push_str(line);
        text.push('\n');
        section = head;
    }
    let left = items.get(shown..).unwrap_or_default();
    if shown == items.len() && !clipped {
        return text;
    }
    let ids = |pick: fn(&Line) -> Option<u32>| -> Vec<u32> {
        left.iter().filter_map(|(_, kind, _)| pick(kind)).collect()
    };
    let mut parts: Vec<String> = Vec::new();
    if clipped {
        parts.push("the last line shown was cut short".to_owned());
    }
    parts.extend(named(
        "the Todo store holds Todos",
        &ids(|h| match h {
            Line::Todo(id) => Some(*id),
            _ => None,
        }),
    ));
    if left.iter().any(|(_, kind, _)| matches!(kind, Line::Pad)) {
        parts.push("`pad_list` names the rest of the Pads".to_owned());
    }
    if left
        .iter()
        .any(|(_, kind, _)| matches!(kind, Line::Changed))
    {
        parts.push(
            "`git diff --stat` in its worktree lists the rest of the Changed files".to_owned(),
        );
    }
    parts.extend(named(
        "the Message store holds Messages",
        &ids(|h| match h {
            Line::Message(id) => Some(*id),
            _ => None,
        }),
    ));
    text.push_str(&format!("\n(The brief is cut here: {}.)", parts.join("; ")));
    text
}

impl crate::core::State<'_> {
    fn mark_quota_exhausted(
        &self,
        id: &str,
        until: i64,
    ) -> Result<Option<(String, String)>, RpcError> {
        let node = self.shared().node(id)?;
        let Some(engine) = node.engine() else {
            return Ok(None);
        };
        let Some(model) = node.model().or_else(|| {
            models::list()
                .engines
                .into_iter()
                .find(|offer| offer.id == engine)
                .and_then(|offer| offer.models.into_iter().next())
                .map(|choice| choice.id)
        }) else {
            return Ok(None);
        };
        let class = auto_route::WorkClass::Fix.name();
        let mut rail = self.rail();
        rail.mark_exhausted(&engine, &model, until)?;
        if engine == crate::agy::engine().0 {
            let launched = crate::agy::models::launch_model(&model, node.effort().as_deref(), true)
                .unwrap_or_else(|| model.clone());
            let group = crate::agy::group_of(&launched);
            for sibling in models::list()
                .engines
                .into_iter()
                .filter(|offer| offer.id == engine)
                .flat_map(|offer| offer.models)
                .filter(|choice| crate::agy::group_of(&choice.id) == group)
            {
                rail.mark_exhausted(&engine, &sibling.id, until)?;
            }
        }
        if node.route_reason().is_none() || node.kind() == NodeKind::Workstream {
            return Ok(None);
        }
        rail.record_outcome(&engine, &model, class, false)?;
        Ok(Some((engine, model)))
    }
}

impl Agents {
    pub async fn diff_stat(&self, id: &str) -> Option<String> {
        let worktree = self.shared.worktree_on_core(id).await.ok()??;
        crate::lane::unlaned()
            .joined(move || {
                let mut command = rpc::busy::command("git");
                command.arg("-C").arg(&worktree.path).args([
                    "--no-pager",
                    "diff",
                    "--stat",
                    "--no-color",
                ]);
                let out = rpc::busy::output(&mut command).ok()?;
                let text = String::from_utf8(out.stdout).ok()?;
                (out.status.success() && !text.trim().is_empty()).then_some(text)
            })
            .await
            .ok()?
    }

    pub fn now(&self) -> i64 {
        (self.shared.clock)()
    }

    pub fn live_agent(&self, id: &str) -> bool {
        !self.is_door_now(id)
            && self
                .shared
                .node(id)
                .is_ok_and(|node| node.kind() == NodeKind::Agent)
            && self.running(id)
    }

    pub fn live_door(&self, id: &str) -> bool {
        self.is_door_now(id) && self.running(id)
    }

    fn running(&self, id: &str) -> bool {
        matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if !run.ended())
    }

    pub async fn pickable(&self, id: &str, live: bool) -> Result<RailNode, RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<RailNode, RpcError> {
                let door = crate::rail::agent_id(&id)
                    .and_then(|node| state.rail().node(node))
                    .is_ok_and(|node| node.kind() == NodeKind::Workstream);
                let node = state.shared().node(&id)?;
                if door || node.kind() != NodeKind::Agent {
                    return Err(RpcError::conflict(format!(
                        "{id} is a Door: nothing to pick up"
                    )));
                }
                if !live
                    && matches!(state.runs().slot(&id), Some(Slot::Running(run)) if !run.ended())
                {
                    return Err(RpcError::conflict(format!(
                        "{id} is running: nothing to pick up"
                    )));
                }
                Ok(node)
            })
            .await
    }

    pub async fn order_of_successor(&self, id: &str) -> Result<Option<String>, RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let details = state.rail().spawn_prompt(crate::rail::agent_id(&id)?)?;
                let order = state.shared().node(&id)?.work();
                Ok(order
                    .filter(|_| details.is_none())
                    .map(|order| crate::order::steer(&order, None)))
            })
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_pickup(
        &self,
        ctx: &Ctx,
        id: &str,
        pad: &str,
        note: Option<&str>,
        briefing: bool,
        engine: Option<&str>,
        started: Option<Started<'_>>,
    ) -> Result<RailNode, RpcError> {
        self.pickup(ctx, id, pad, note, briefing, engine, started)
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
        self.pickup(ctx, id, pad, Some(note), false, Some(models::AUTO), started)
            .await
    }

    pub async fn note_quota_exhausted(
        &self,
        id: &str,
        until: i64,
    ) -> Result<Option<(String, String)>, RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| state.mark_quota_exhausted(&id, until))
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn pickup(
        &self,
        ctx: &Ctx,
        id: &str,
        pad: &str,
        note: Option<&str>,
        briefing: bool,
        engine: Option<&str>,
        started: Option<Started<'_>>,
    ) -> Result<RailNode, RpcError> {
        let node = self.pickable(id, false).await?;
        let worktree = self.shared.worktree_on_core(id).await?;
        let keeps = engine.is_none_or(|named| Some(named) == node.engine().as_deref());
        let order = node.work();
        let wire = id.to_owned();
        let (role, pin) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                let key = crate::rail::agent_id(&wire)?;
                Ok((rail.role(key)?, rail.pin(key)?))
            })
            .await?;
        let given = note.is_some();
        let note = note.unwrap_or_default();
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
        let frame = |text: &str, cut: bool| {
            if !given {
                return String::new();
            }
            frame_pickup(
                pad,
                &node.name,
                note.starts_with(BRIEF_HEAD),
                briefing,
                text,
                cut,
            )
        };
        let pin_len = pin
            .as_ref()
            .and_then(crate::order::pin_line)
            .map_or(0, |line| "\n\n".len() + line.len());
        let mut details = frame(text, cut);
        let mut order = order;
        let wrapped = |order: &Option<Order>, details: &str| {
            pin_len
                + match order {
                    Some(order) => crate::order::steer(order, given.then_some(details)).len(),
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
                details: given.then(|| details.clone()),
                role,
            }),
            inherits: Some(node.id.clone()),
        };
        let params = serde_json::from_value(serde_json::json!({
            "cwd": worktree.as_ref().map_or_else(
                || self.project_dir().to_path_buf(),
                |tree| tree.path.clone(),
            ),
            "parent": node.parent,
            "name": Some(continues(&node.name)),
            "order": order,
            "prompt": (given && order.is_none()).then_some(&details),
            "engine": engine.map(str::to_owned).or_else(|| node.engine()),
            "model": node.model().filter(|_| keeps),
            "effort": node.effort().filter(|_| keeps),
        }))
        .map_err(RpcError::internal)?;
        let fresh = self.spawn_in(ctx, params, Some(&takes)).await?;
        if let Some(started) = started {
            started(&fresh, &details);
        }
        if let Err(error) = self.shared.retire(Actor::user(), id).await {
            log::warn!(
                "agents: {id} stays on the Rail beside {}: {error}",
                fresh.id
            );
        }
        Ok(fresh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::shared_over_temp_dir;
    use std::sync::Arc;

    const UNTIL: i64 = 4_102_444_800_000;

    fn agent(shared: &Shared, engine: &str, model: Option<&str>, reason: Option<&str>) -> String {
        shared
            .rail()
            .insert_agent(crate::rail::NewAgent {
                name: "a",
                engine: Some(engine),
                model,
                route_reason: reason,
                ..Default::default()
            })
            .unwrap()
            .base
            .id
    }

    fn history(shared: &Shared) -> crate::models::History {
        shared.rail().route_history("fix", 0).unwrap()
    }

    #[test]
    fn ar15_a_door_that_hits_quota_marks_its_engine_and_starts_nothing() {
        let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let door = agent(&shared, "claude-code", None, None);
        assert_eq!(
            crate::core::State::of(&shared)
                .mark_quota_exhausted(&door, UNTIL)
                .unwrap(),
            None
        );
        let first = models::list()
            .engines
            .into_iter()
            .find(|offer| offer.id == "claude-code")
            .unwrap()
            .models[0]
            .id
            .clone();
        let seen = history(&shared);
        assert_eq!(
            seen.exhausted.get(&("claude-code".to_owned(), first)),
            Some(&UNTIL)
        );
        assert!(seen.outcomes.is_empty());
    }

    #[test]
    fn ar15_a_marked_pair_is_skipped_by_the_next_automatic_start() {
        let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let named = agent(&shared, "claude-code", Some("opus"), None);
        assert_eq!(
            crate::core::State::of(&shared)
                .mark_quota_exhausted(&named, UNTIL)
                .unwrap(),
            None
        );
        let seen = history(&shared);
        let pair = ("claude-code".to_owned(), "opus".to_owned());
        assert_eq!(seen.exhausted.get(&pair), Some(&UNTIL));
        assert!(seen.outcomes.is_empty());
        let routed = agent(&shared, "claude-code", Some("sonnet"), Some("why"));
        assert_eq!(
            crate::core::State::of(&shared)
                .mark_quota_exhausted(&routed, UNTIL)
                .unwrap(),
            Some(("claude-code".to_owned(), "sonnet".to_owned()))
        );
        assert_eq!(history(&shared).outcomes.len(), 1);
    }

    #[test]
    fn ar15_an_agy_tier_stop_marks_every_listed_model_of_its_group() {
        crate::agy::models::TEST_READ.with(|read| {
            *read.borrow_mut() = Some(
                [
                    "gemini-4-neon-medium",
                    "gemini-4-hydrogen-low",
                    "claude-opus-5-5-low",
                ]
                .map(|id| (id.to_owned(), id.to_owned()))
                .to_vec(),
            );
        });
        let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let node = agent(&shared, "agy", Some("opus"), None);
        crate::core::State::of(&shared)
            .mark_quota_exhausted(&node, UNTIL)
            .unwrap();
        let seen = history(&shared).exhausted;
        crate::agy::models::TEST_READ.with(|read| *read.borrow_mut() = None);
        let marked = |id: &str| seen.contains_key(&("agy".to_owned(), id.to_owned()));
        assert!(
            marked("gemini-4-neon-medium") && marked("gemini-4-hydrogen-low"),
            "{seen:?}"
        );
        assert!(!marked("claude-opus-5-5-low"));
    }
}
