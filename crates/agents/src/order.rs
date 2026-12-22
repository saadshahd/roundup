//! O2: the Steer an Agent's order becomes at its first `SessionStart`.

use crate::rail_view::{valid_explicit_order, valid_order};
use contracts::agent::{Order, Pin};
use rpc::{RpcError, code};

/// What a Clarification order's Steer tells the Agent after the question.
const CLARIFY: &str = "Find the intent and elicit what is missing, asking whom \
    `agent_context` names under `ask`. Then record a Work order with `agent_set_order`.";

/// Whether `prompt` is the Steer of a Clarification order, which names no Agent: a question that
/// is no one's ask must not become the Agent's name (A44).
pub(crate) fn is_clarification_steer(prompt: &str) -> bool {
    prompt.contains(CLARIFY)
}

/// For a Work order, the ask, then `Done when:` and the done condition (left out when absent),
/// then `Limits:` and one line per limit (left out when there are none), then the Spawn prompt
/// under `Details:` (left out when there is none, O9). For a Clarification order, the question
/// and what to do about it.
pub(crate) fn steer(order: &Order, prompt: Option<&str>) -> String {
    match order {
        Order::Work {
            ask, done, limits, ..
        } => {
            let mut text = ask.clone();
            if let Some(done) = done {
                text.push_str(&format!("\n\nDone when: {done}"));
            }
            if !limits.is_empty() {
                let lines: String = limits.iter().map(|limit| format!("\n- {limit}")).collect();
                text.push_str(&format!("\n\nLimits:{lines}"));
            }
            if let Some(prompt) = prompt {
                text.push_str(&format!("\n\nDetails:\n{prompt}"));
            }
            text
        }
        Order::Clarification { question } => format!("{question}\n\n{CLARIFY}"),
    }
}

/// A8645f: the line that ends the first Steer of a child that has a pin, with its size and no text.
/// A pin with no fact and no draft names nothing, so it has no line.
pub(crate) fn pin_line(pin: &Pin) -> Option<String> {
    let facts = match pin.facts.len() {
        0 => None,
        1 => Some("1 fact".to_owned()),
        n => Some(format!("{n} facts")),
    };
    let (size, them) = match (facts, pin.draft.is_some()) {
        (Some(facts), true) => (format!("{facts} and a draft"), "them"),
        (Some(facts), false) => (facts, "them"),
        (None, true) => ("a draft".to_owned(), "it"),
        (None, false) => return None,
    };
    Some(format!(
        "Pinned: {size}. Read {them} with agent_context before you start."
    ))
}

/// Supplied words, or an explicit order on its first Attempt; retained orders stay passive.
pub(crate) fn first_input(
    first: Option<String>,
    work: Option<&Order>,
    details: Option<&str>,
    pin: Option<&Pin>,
    has_order_revision: bool,
    attempt: &str,
) -> Option<String> {
    match first {
        Some(text) => (!text.is_empty()).then_some(text),
        None => opening(work, details, pin, has_order_revision).filter(|_| attempt == "1"),
    }
}

/// An explicit order's first Steer, as the node's first Attempt sent it.
pub(crate) fn opening(
    work: Option<&Order>,
    details: Option<&str>,
    pin: Option<&Pin>,
    has_order_revision: bool,
) -> Option<String> {
    work.filter(|_| has_order_revision).map(|work| {
        let mut text = steer(work, details);
        if let Some(line) = pin.and_then(pin_line) {
            text.push_str(&format!("\n\n{line}"));
        }
        text
    })
}

const ROLE_NEED: &str = "a `role`: `job` for one bounded outcome that ends with a report, \
     `consult` for a Subagent that answers questions and rests, `mode` for a Mode under you that \
     keeps a first prompt and asks the user";
const ORDER_NEED: &str = "an `order` with the ask, the done condition and the limits; add it, \
     and keep the working detail in `prompt`";

const KIND_NEED: &str = "`order.kind`, `work` or `clarification`, for example \
     `{\"kind\":\"work\",\"ask\":\"…\",\"limits\":[]}`";

/// SOK1: a spawn whose `order` is an object without `kind` is told to add it, with a missing `role` named in the same refusal.
pub(crate) fn check_kind(value: &serde_json::Value, by_agent: bool) -> Result<(), RpcError> {
    let kindless = value
        .get("order")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|order| !order.contains_key("kind"));
    if !kindless {
        return Ok(());
    }
    let mut needs = Vec::new();
    if by_agent && value.get("role").is_none_or(serde_json::Value::is_null) {
        needs.push(ROLE_NEED);
    }
    needs.push(KIND_NEED);
    Err(RpcError::new(
        code::INVALID_PARAMS,
        format!("a spawn needs {}", needs.join("; and ")),
    ))
}

/// DCL9, SPR1: an Agent's spawn names Job, Consult or Mode and every missing field at once.
pub(crate) fn check_role(
    role: Option<contracts::agent::SpawnRole>,
    by_agent: bool,
    lacks_order: bool,
) -> Result<Option<contracts::agent::SpawnRole>, RpcError> {
    if by_agent && (role.is_none() || lacks_order) {
        let mut needs = Vec::new();
        if role.is_none() {
            needs.push(ROLE_NEED);
        }
        if lacks_order {
            needs.push(ORDER_NEED);
        }
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            format!("an Agent's spawn needs {}", needs.join("; and ")),
        ));
    }
    if !by_agent && role.is_some() {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "`role` is for an Agent's spawn",
        ));
    }
    Ok(role)
}

pub(crate) fn check_fits(
    order: &Order,
    prompt: Option<&str>,
    pin: Option<&Pin>,
    role: Option<contracts::agent::SpawnRole>,
) -> Result<(), RpcError> {
    let pin_len = pin
        .and_then(pin_line)
        .map_or(0, |line| "\n\n".len() + line.len());
    let hint_len = if role == Some(contracts::agent::SpawnRole::Job) {
        crate::rail::hint_reserve()
    } else {
        0
    };
    let size = steer(order, prompt).len() + pin_len + hint_len;
    let limit = crate::context_fit::MAX_BODY_BYTES;
    if size > limit {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            format!(
                "body must be 1 to {limit} bytes; the order text is {size} bytes, {} over",
                size - limit
            ),
        ));
    }
    Ok(())
}

/// O2, O8: the Order a spawn starts with and the prompt kept beside it.
pub(crate) fn order_of(
    prompt: Option<String>,
    order: Option<Order>,
    by_agent: bool,
) -> Result<(Option<Order>, Option<String>), RpcError> {
    let explicit = order.is_some();
    let (order, spawn_prompt) = match (prompt, order) {
        (Some(prompt), Some(order)) if by_agent => (Some(order), Some(prompt)),
        (Some(_), Some(_)) => {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "prompt and order are exclusive",
            ));
        }
        (Some(_), None) if by_agent => {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("an Agent's spawn needs {ORDER_NEED}"),
            ));
        }
        (Some(prompt), None) => (Some(Order::work(&prompt)), None),
        (None, order) => (order, None),
    };
    let order = match order {
        Some(order) if explicit => Some(valid_explicit_order(order)?),
        Some(order) => {
            valid_order(&order)?;
            Some(order)
        }
        None => None,
    };
    Ok((order, spawn_prompt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o2_a_work_order_steers_the_ask_then_one_line_per_limit() {
        let order = Order::Work {
            title: None,
            ask: "fix the build".into(),
            done: Some("CI is green".into()),
            limits: vec!["touch CI".into(), "push".into()],
        };
        assert_eq!(
            steer(&order, Some("see the log")),
            "fix the build\n\nDone when: CI is green\n\nLimits:\n- touch CI\n- push\n\nDetails:\nsee the log"
        );
        assert_eq!(steer(&Order::work("fix the build"), None), "fix the build");
    }
}
