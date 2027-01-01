use super::*;
use crate::core::here;

const PROMPTS_MAX: usize = 8;
const PROMPT_BYTES: usize = 1024;
const INPUT_BYTES: usize = 6 * 1024;

fn prompt_text(record: &serde_json::Value) -> Option<String> {
    if record.get("type").and_then(|t| t.as_str()) != Some("user") {
        return None;
    }
    let text = match record.get("message").and_then(|m| m.get("content"))? {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter(|part| part.get("type").and_then(|t| t.as_str()) == Some("text"))
            .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| head(text, PROMPT_BYTES))
}

fn head(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn model_input(guide: Option<&str>, records: &[u8]) -> String {
    let mut prompts: Vec<String> = records
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
        .filter_map(|record| prompt_text(&record))
        .collect();
    prompts.reverse();
    let mut input = guide.map_or_else(String::new, |guide| format!("Naming guide:\n{guide}\n\n"));
    input.push_str("Newest user prompts first:");
    let mut room = INPUT_BYTES;
    for prompt in prompts.into_iter().take(PROMPTS_MAX) {
        let line = format!("\n\n- {prompt}");
        if line.len() > room {
            break;
        }
        room -= line.len();
        input.push_str(&line);
    }
    input
}

impl Agents {
    pub(super) async fn rail_regenerate_name(
        &self,
        ctx: &Ctx,
        p: contracts::agent::RegenerateNameParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let shared = &self.shared;
        let id = p.id;
        shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
        let key = id.clone();
        let (session, cwd, guide) = shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let shared = state.shared();
                let node = shared.node(&key)?;
                let invalid = |why: &str| {
                    RpcError::new(rpc::code::INVALID_PARAMS, format!("cannot name {key}: {why}"))
                };
                if matches!(&node.role, contracts::agent::Role::Agent(agent) if agent.mode_prompt.as_deref().is_some_and(|p| !p.trim().is_empty()))
                {
                    return Err(invalid("a Mode has no conversation to name it from"));
                }
                let Some((session, cwd)) = state.rail().conversation(crate::rail::agent_id(&key)?)?
                else {
                    return Err(invalid("it has no conversation"));
                };
                Ok((session, cwd, shared.wiring.naming()?.guide))
            })
            .await?;
        let records = self
            .launcher
            .record_conversation(Path::new(&cwd), &session)?;
        let input = model_input(guide.as_deref(), &records);
        let answer = tokio::time::timeout(
            crate::claude_code::REGENERATE_BOUND,
            self.launcher.regenerate_call().name(&input),
        )
        .await
        .unwrap_or_else(|_| {
            Err(format!(
                "no answer in {} seconds",
                crate::claude_code::REGENERATE_BOUND.as_secs()
            ))
        })
        .map_err(|cause| RpcError::internal(format!("the name for {id}: {cause}")))?;
        let wanted = name::given(&answer)
            .map_err(|cause| RpcError::internal(format!("the name for {id}: {cause}")))?;
        let (actor, key) = (ctx.actor.clone(), id.clone());
        let node = shared
            .on_state(here!(), move |state| -> Result<RailNode, RpcError> {
                let mut rail = state.rail();
                let agent = crate::rail::agent_id(&key)?;
                let before = rail.node(agent)?.base;
                let siblings = rail.tree()?;
                let taken = siblings
                    .iter()
                    .filter(|node| node.id != key && node.parent == before.parent)
                    .map(|node| node.name.as_str());
                let unique = name::unique(&wanted, taken);
                let node = rail.rename(agent, &unique)?;
                rail.set_user_named(agent)?;
                if node.name != before.name {
                    state.shared().bus.emit(
                        actor,
                        EventData::RailRenamed {
                            id: node.id.clone(),
                            name: node.name.clone(),
                        },
                    );
                }
                if let Some(slot) = state.runs().slot_mut(&key) {
                    slot.settle_name();
                }
                Ok(node)
            })
            .await?;
        Self::touch_rail(ctx, &id)?;
        ctx.emit(EventData::RailChanged);
        shared.node_on_core(&node.id).await
    }
}
