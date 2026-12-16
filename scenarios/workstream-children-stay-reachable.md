# A Workstream's children never end at the root without a Door (WS10322)

Module: `crates/agents`, `crates/rupd`. Ids: WS10322a, WS10322b. Work order: #10322. The user's report: a stopped Workstream was continued, then removed; its Agents stayed at the Project root with no Door, and its OpenCode Door had no recorded conversation id, so it could not resume. Narrows A34 (`scenarios/workstream-remove.md`), whose kept Agents move to the Project root, and adds no RPC method and no public type (policy).

**WS10322a continuing or removing a Workstream leaves no child at the root.** Given a stopped Workstream with two or more child Agents, when the user continues its work (a new Door order, `agent.continueHere` or `agent.resume` of its Door), then every child sits under the successor Workstream and none has a null parent. Given the same Workstream, when the user removes it with `rail.remove {id}` (scope `this`), then either each Agent A34 keeps is moved under the Workstream's successor, or, when no successor exists, the call is refused with an error and the Rail is unchanged; no kept Agent is placed at the Project root while its Workstream's Door could have held it. A34's removal of finished work, `scope: "all"` (U4461) and a Workstream with no children are unchanged.

Observer: `ws10322a_continue_keeps_children_under_the_successor` and `ws10322a_remove_never_leaves_a_child_at_the_root` in `crates/agents/tests/scenarios/`, over the Rail store with two children and no process: after each action, assert no child's parent is null.

**WS10322b a Door records its conversation id on every Engine.** Given an OpenCode Door the user started, when it stops (user stop, exit or host loss), then its node records the conversation id (`has_conversation` is true) and `agent.resume {id}` resumes that session. The same holds for each other Engine the Agents module supports.

Observer: `ws10322b_a_stopped_opencode_door_resumes_its_session` in `crates/agents/tests/scenarios/`, with a fake OpenCode that reports a session id, parameterized over every Engine: assert `has_conversation` after the stop and that `agent.resume` launches with that id.

Policy: P1 and P9 hold; neither action launches a program the user did not ask for. No App surface, Token or native Mac observation changes.
