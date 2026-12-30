use super::*;

pub(super) fn agent_context() -> Offered {
    Offered {
        input: Input::OwnId,
        ..offered_without_params(
            "agent.context",
            "Ask where you stand now: whom you report to, whom to ask, your peers, your open Todos and the Models you may start a child on.",
        )
    }
}

pub(super) fn agent_digest() -> Offered {
    Offered {
        input: Input::OwnId,
        ..offered_without_params(
            "agent.digest",
            "Ask what each of your direct children did: its Kind, its last line, its open Todos and the Pads it wrote since you were last told.",
        )
    }
}

pub(super) fn agent_wake() -> Offered {
    offered::<agent::WakeParams>(
        "agent.wake",
        "Ask to be woken when all, or with `any` the first, of the named Agents (`ids`, required) finish (idle, done, error or needs-you). Due in 60 minutes unless `within` (1 to 1440 minutes) is set. Returns at once with `{id, fired}`, and `why` when it did not fire; then end your turn instead of polling. You get one note with each Agent's Kind and last words, and the request is gone. Asking again on the same Agents renews that wait (new `within`, same `id`) instead of adding one.",
    )
}

pub(super) fn agent_wait_end() -> Offered {
    with_own_id::<agent::WaitEndParams>(
        "agent.wait_end",
        "agent_wait_end",
        "End one of your own waits that your node lists as endable (a wake or an ask), by its `wait` id, and go on without it. Ending a wait that already ended succeeds and says so. A shell, background Agents or a Todo blocker is ended where its record is held, not here.",
    )
}

pub(super) fn todo_list() -> Offered {
    offered::<contracts::todo::ListParams>(
        "todo.list",
        "List Todos: open ones only, 50 at most, unless `done` or `limit` (1 to 500) says otherwise. The reply is `{todos, total, truncated}`, `total` counting every match. Pass `owner` (`me` for your own Todos) to narrow.",
    )
}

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

pub(super) fn agent_set_order() -> Offered {
    with_own_id::<agent::SetOrderParams>(
        "agent.setOrder",
        "agent_set_order",
        "Replace your own order: a Work order once the ask is clear, or a Clarification order while a question is open.",
    )
}

pub(super) fn workstream_clear_finished() -> Offered {
    with_own_id::<workstream::ClearFinishedParams>(
        "workstream.clear_finished",
        "workstream_clear_finished",
        "Once the Workstream has settled, clear its finished work in this one call, in the same turn as your summary: name the children (`agents` by name or id, `todos` by number, `pads` by name) you judge finished. The Daemon checks each against its own rule and removes the ones that qualify so the user can restore them; it keeps and names the rest with a reason (`unlanded`, `asking`, `open_todo`, `blocker_of_open_todo`, `linked_by_open_todo`, `shown_message`, `deliverable`, `not_finished`, `waiting`, `unreported`, `dirty_worktree`, `worktree_unchecked` (Git did not answer: ask again later), `not_in_workstream`). Put the result's `summary` line, which carries the counts and the restore link, in your settlement summary.",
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

pub(super) fn agent_spawn() -> Offered {
    offered::<agent::SpawnParams>("agent.spawn", spawn_description())
}

pub(super) fn agent_extras() -> Offered {
    Offered {
        ..offered_without_params(
            "agent.extras",
            "List the skills, plugins and MCP servers of the user's setup that `agent_spawn`'s `extras` and `agent_extras_add` accept.",
        )
    }
}

pub(super) fn agent_extras_add() -> Offered {
    Offered {
        ..offered::<agent::ExtrasAddParams>(
            "agent.extras_add",
            "Give a running child of yours skills, plugins or MCP servers by name. The child is stopped and relaunched with its conversation; an unknown name fails and the child keeps running.",
        )
    }
}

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

#[derive(JsonSchema)]
#[schemars(
    description = "`extension_run`: run the command `command` of the Extension `extension` with `args`."
)]
pub(super) struct ExtensionRunParams {
    #[allow(dead_code)]
    extension: String,
    #[allow(dead_code)]
    command: String,
    #[allow(dead_code)]
    args: Option<Vec<contracts::action::ActionPair>>,
}

pub(super) fn extension_run() -> Offered {
    Offered {
        tool: Tool::new(
            "extension_run",
            "Run a command of an Extension that is on in your Project, as you, with the result and refusals `rup <extension> <command>` gives. Give `extension`, `command` and `args` (a list of `{key, value}`; none when the command takes none). It runs Extension commands only. Use it to report how a step went, for example extension `hum`, command `step-ended`, args `[{\"key\":\"event\",\"value\":\"<event>\"}]`.",
            schema_of::<ExtensionRunParams>(),
        ),
        ..offered::<ExtensionRunParams>("action.run", "")
    }
}
