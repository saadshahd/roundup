//! The tools whose input the shim fills or reshapes, each built beside its reason.
use super::*;

/// E4: `agent.context` takes `{id}`; the shim fills it, so the Agent's tool takes no input.
pub(super) fn agent_context() -> Offered {
    Offered {
        input: Input::OwnId,
        ..offered_without_params(
            "agent.context",
            "Ask where you stand now: whom you report to, whom to ask, your peers, your open Todos and the Models you may start a child on.",
        )
    }
}

/// B20: `agent.digest` takes `{id}`; the shim fills it, so a Door's tool takes no input.
pub(super) fn agent_digest() -> Offered {
    Offered {
        input: Input::OwnId,
        ..offered_without_params(
            "agent.digest",
            "Ask what each of your direct children did: its Kind, its last line, its open Todos and the Pads it wrote since you were last told.",
        )
    }
}

/// B41, B56a: ask to be woken when named Agents finish, or after a deadline. The caller is the Agent itself, so `id` is not a parameter.
pub(super) fn agent_wake() -> Offered {
    offered::<agent::WakeParams>(
        "agent.wake",
        "Ask to be woken when all, or with `any` the first, of the named Agents (`ids`, required) finish (idle, done, error or needs-you). Due in 60 minutes unless `within` (1 to 1440 minutes) is set. Returns at once with `{id, fired}`, and `why` when it did not fire; then end your turn instead of polling. You get one note with each Agent's Kind and last words, and the request is gone.",
    )
}

pub(super) fn todo_list() -> Offered {
    offered::<contracts::todo::ListParams>(
        "todo.list",
        "List Todos: open ones only, 50 at most, unless `done` or `limit` (1 to 500) says otherwise. The reply is `{todos, total, truncated}`, `total` counting every match. Pass `owner` (`me` for your own Todos) to narrow.",
    )
}

/// A8646a: the parent's one call per report from a child with a pin, named as the spec names it.
pub(super) fn agent_check_report() -> Offered {
    Offered {
        tool: Tool::new(
            "agent_check_report",
            "Call once on each report from a child that has a pin: one verdict per pin fact (its number: the fact's position in the `pin.facts` you passed to `agent_spawn`, counted from 1), `held`, `drifted` or `clashed`, with a note of one or two lines for `drifted` and `clashed`. One verdict is `{\"fact\":1,\"kind\":\"held\"}`, and `{\"fact\":2,\"kind\":\"drifted\",\"note\":\"why\"}` carries a note. A `drifted` verdict sends the child a note to fix it; a later `held` marks the drift fixed. When a pin fact and a check (a test, a review or a design rule) cannot both hold, record `clashed` and ask once, whom `agent_context` names under `ask`, one question holding in order: the title `Pin fact <n> and <the check> cannot both hold`; the user's pick word for word with its date; the conflict in one line; the draft's link from the pin; and two choices, keep the pick or take the check. The draft is a link the user opens, never an image, since Terminals show no pictures.",
            schema_of::<agent::CheckReportParams>(),
        ),
        ..offered::<agent::CheckReportParams>("agent.checkReport", "")
    }
}

/// O4, U2773c: the shim fixes the target to the caller's own id while preserving
/// the Order and optional captured base.
pub(super) fn agent_set_order() -> Offered {
    with_own_id::<agent::SetOrderParams>(
        "agent.setOrder",
        "agent_set_order",
        "Replace your own order: a Work order once the ask is clear, or a Clarification order while a question is open.",
    )
}

/// M5159b: a Door's rewind of its children through each provider's own rewind. The shim fills `id`
/// with the Door's own id.
pub(super) fn workstream_rewind() -> Offered {
    with_own_id::<workstream::RewindParams>(
        "workstream.rewind",
        "workstream_rewind",
        "Ask each named child's provider to rewind it through the provider's own feature: Claude Code restores the child's files to the state at the user message `turn` of its conversation. Name each child (direct or nested, never yourself) with its `turn`; the result says for each `rewound`, `unavailable` (the provider has no rewind) or `failed` and why. Commits, pushes and Issues are never undone, and nothing is typed into the child's Terminal.",
    )
}

/// SCL8673a: a settled Workstream's Door clears its finished children in one call. The shim fills
/// `id` with the Door's own id.
pub(super) fn workstream_clear_finished() -> Offered {
    with_own_id::<workstream::ClearFinishedParams>(
        "workstream.clear_finished",
        "workstream_clear_finished",
        "Once the Workstream has settled, clear its finished work in this one call, in the same turn as your summary: name the children (`agents` by name or id, `todos` by number, `pads` by name) you judge finished. The Daemon checks each against its own rule and removes the ones that qualify so the user can restore them; it keeps and names the rest with a reason (`unlanded`, `asking`, `open_todo`, `blocker_of_open_todo`, `linked_by_open_todo`, `shown_message`, `deliverable`, `not_finished`, `unreported`, `dirty_worktree`, `worktree_unchecked` (Git did not answer: ask again later), `not_in_workstream`). Put the result's `summary` line, which carries the counts and the restore link, in your settlement summary.",
    )
}

pub(super) fn message_report() -> Offered {
    with_own_id::<contracts::message::ReportParams>(
        "message.report",
        "message_report",
        "Report your own Attempt's result for an exact delivered instruction and published output. This is a claim, not acceptance or verification. Use the same key for retries.",
    )
}

fn spawn_description() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        format!(
            "Start a child Agent in a folder of this Project; omit `cwd` to start it where you are. Put a `title` of at most six words, the one-sentence ask (one short line; over 200 characters it is shown cut and the whole text is kept), the done condition and the limits in `order`, which takes a `kind` of `work` (or `clarification`), and the working detail in `prompt`. The whole order text, `prompt` plus `ask`, `done` and `limits` together, is capped at {cap} bytes and a longer one is refused; put detail beyond it in a Pad and name the Pad in `prompt`. A `prompt` without an `order` is refused. Name its `role`: `job` for one bounded outcome that ends with a report, `consult` for a child that answers questions and rests when idle, `mode` (a root Agent outside any Workstream only) for a Mode beneath you that keeps `prompt` as its saved first prompt, takes no `order`, and asks the user directly; a call without a role is refused. Name the child after its task. The child's Home is you.",
            cap = agents::MAX_BODY_BYTES
        )
    })
}

/// F3, A26: the tool every Agent is offered; its child sits under it.
pub(super) fn agent_spawn() -> Offered {
    offered::<agent::SpawnParams>("agent.spawn", spawn_description())
}

/// LC7: the names a Door may give a child, by kind.
pub(super) fn agent_extras() -> Offered {
    Offered {
        ..offered_without_params(
            "agent.extras",
            "List the skills, plugins and MCP servers of the user's setup that `agent_spawn`'s `extras` and `agent_extras_add` accept.",
        )
    }
}

/// LC8: add extras to a running child.
pub(super) fn agent_extras_add() -> Offered {
    Offered {
        ..offered::<agent::ExtrasAddParams>(
            "agent.extras_add",
            "Give a running child of yours skills, plugins or MCP servers by name. The child is stopped and relaunched with its conversation; an unknown name fails and the child keeps running.",
        )
    }
}

/// U5531a: the id names the child, never the caller.
pub(super) fn agent_set_visibility() -> Offered {
    let mut offer = offered::<agent::SetVisibilityParams>(
        "agent.setVisibility",
        "Choose shown or internal for a direct child. Internal is refused while the child needs you or has an error.",
    );
    offer.tool.name = "agent_set_visibility".into();
    offer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cw4_agent_spawn_schema_leaves_cwd_optional() {
        let tool = agent_spawn().tool;
        let required = tool
            .input_schema
            .get("required")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();
        assert!(!required.iter().any(|name| name == "cwd"), "{required:?}");
        assert!(
            tool.description
                .unwrap_or_default()
                .contains("omit `cwd` to start it where you are")
        );
    }

    #[test]
    fn ax11817_the_spawn_description_states_the_order_text_cap() {
        let spawn = commands(false)
            .into_iter()
            .find(|offer| offer.method == "agent.spawn")
            .expect("agent.spawn is offered");
        let text = spawn.tool.description.as_deref().unwrap_or_default();
        assert!(
            text.contains(&format!("{} bytes", agents::MAX_BODY_BYTES)),
            "{text}"
        );
        assert!(
            text.contains("`prompt` plus `ask`, `done` and `limits`"),
            "{text}"
        );
        assert!(text.contains("Pad"), "{text}");
    }

    #[test]
    fn swb11068a_agent_spawn_offers_worktree_base() {
        let spawn = commands(false)
            .into_iter()
            .find(|offer| offer.method == "agent.spawn")
            .expect("agent.spawn is offered");
        let schema = serde_json::Value::Object((*spawn.tool.input_schema).clone());
        let base = &schema["$defs"]["SpawnWorktree"]["properties"]["base"];
        assert!(
            base["description"]
                .as_str()
                .is_some_and(|text| text.contains("default\nbranch")),
            "{base}"
        );
    }
}
