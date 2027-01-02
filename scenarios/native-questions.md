# Native questions and permissions

Work order: [#3564](https://github.com/saadshahd/roundup/issues/3564). Ids: A3564a–A3564f. This is acceptance for implementation; merging this specification delivers no runtime change and leaves the Issue open.

Scope (policy): remove roundup's question/permission interception and presentation across App, Daemon, agents, CLI, MCP, contracts, generated bindings, documentation and proofs in one Contract change. The owner authorizes the module-directory exception. Prefer one implementation PR; if split, each PR removes a complete layer with all its callers, and the next follows immediately. No removed method may retain a caller. #3563 owns removal of every hold, Takeover, ask-first Routes and input guards; this Issue owns removal of automatic question bubbling and its final wait for the user. Keep Agent-to-Agent questions and replies as ordinary Messages. Coordinate shared edits on the Issues; do not expand this work into a replacement conversation UI or transport. No new RPC or question protocol is requested.

The first journey's Intervene stage is satisfied here by selecting the requesting Agent's Terminal, answering there and observing it continue. This supersedes the custom-answer requirement in that stage, without claiming a new journey audit. The implementation updates the active principles and domain documentation to agree; frozen loop files remain user-owned.

**A3564a the user answers in the requesting Agent's Terminal.** Given a user-started Agent, a nested Mode (A7494b) or a Door with no coordinating Agent, each with its own Terminal, when either invokes Claude Code's native `AskUserQuestion`, then the question remains in that Agent's vendor conversation, the user answers using the vendor control in that Terminal, and the waiting call receives that answer once. roundup provides no question form, permission form, answer buttons, preview card, answer history, folded answer line or revoke action in the centre, Inbox, Rail or timeline. Selecting the Agent still opens its Terminal; an attention entry opens and focuses that same Terminal rather than an App form. An Agent's question or permission prompt cannot be answered by another Agent through roundup, including through Terminal-write/prompt capabilities. User typing remains available. Do not replace the removed tools with keystrokes or another MCP elicitation form (policy).

Observers: `a3564a_native_question_uses_only_the_requesting_terminal` in `crates/rupd/tests/` drives a fake vendor through the production launch and public Daemon seams, observes its native question/answer exchange and continuation, and asserts one returned answer and zero roundup-authored answer bytes. `a3564a_attention_opens_the_requesting_terminal` in `apps/desktop/src/testing/` mounts the actual App with the existing fake App seam to observe Rail pointer selection and keyboard opening focus the requesting Terminal. The real native prompt, user answer and continuation stay in `a3564a_native_question_uses_only_the_requesting_terminal`; A3564e retains the real rendered Rail and Inbox attention activation, Terminal answering and continuation observer. Repeating the real vendor/Daemon startup in the Rail focus observer is not required. Parameterize the Agent and Door cases at the launch seam; do not multiply expensive browser runs. A5482a covers question routing for an Agent that has a coordinating Agent; a nested Mode (A7494b) has none, since its Context's Ask names the user. The native-input authorization probe still covers every role, including a child with an unexpectedly opened native prompt; no Agent may answer it. `a3564a_native_prompt_accepts_only_user_input` probes authenticated Agent and user calls at the existing input-authorization seam while a native question or permission prompt is active: Agent prompt/write attempts fail with zero input bytes, while user input reaches the requesting Terminal. It introduces no vendor-screen parser. The critic observes the absence of the removed presentation on the rendered densest seed, rather than a test asserting layout or copy. Fake-vendor success proves wiring, not Claude Code's renderer (A3564e).

**A3564b native permissions keep the user's configuration.** Given the user's settings, hooks, environment, configured auto mode and allow/ask/deny rules, when any of those four Agent roles starts or resumes, then roundup preserves A3507's configuration precedence and adds no permission interception or auto-allow workaround. It neither changes the user's source settings nor installs a permission-answer hook, prompt tool, permission rule or environment override to replace the removed path. Existing explicit user-selected permission modes and YOLO remain their own contracts; this Issue adds no permission choice. A lean tool allowlist includes `AskUserQuestion` with and without roundup MCP, retaining its other role restrictions. Routine state hooks may observe a native request but cannot hold it, answer it or change its outcome. The vendor's own prompt/auto behavior determines whether a particular tool needs user input (policy).

Observer: extend the production-command construction fixtures in `crates/agents/tests/launch/lean.rs` as `a3564b_native_questions_preserve_each_roles_setup`, covering all production roles, MCP on/off, start/resume, an auto default, conflicting allow/ask/deny entries and a user-owned permission hook. Assert effective user settings and source-file equality, native question availability, absence of roundup interception and absence of new allow/bypass defaults without spawning a program. Reuse A3507a's gateway guard and A3507b's precedence assertions; do not duplicate them. Retain state-hook Status tests with their custom-store dependencies removed. A native request can produce `needs-you` without a roundup-owned question record; answering and subsequent normal observations resume working/idle without one (assert in A3564a's fake-vendor exchange). The implementation amends P3's one-record-per-needs-you rule accordingly (policy).

**A3564c Agents ask and reply through their inboxes.** Given two fake Agents in one Project with working Claude inboxes, when the first sends the second a `question` Message through its authenticated public MCP tool and the second sends a `note` reply naming that Message in `replyTo`, then the second receives the exact question and original sender/id through its inbox, and the first receives the exact reply, reply link and answering identity through its own inbox once. Neither delivery types Terminal input, opens a user question/permission view, nor invokes the native user-question tool. Passing the former hop bound and replaying idle edges creates no forwarded question, parent notification or Message to the user. Native prompts remain exclusively the user's channel: another Agent never answers them. Each role's Brief directs peer questions to Messages. An Agent with a coordinating Agent sends every question for the user to that Agent as a `question` Message; only an Agent without one asks the user with `AskUserQuestion`. This includes the no-roundup-MCP Brief's existing CLI route for Messages (policy; A5482a–c).

Observer: `a3564c_two_agents_exchange_a_question_and_reply_without_a_view` in `crates/rupd/tests/` uses the real Daemon, authenticated public MCP calls and two fake inbox peers; inspect the actual peer entries and transcript receipts plus durable Message records, count both deliveries and Terminal writes, and drive the old timeout as an injected clock event. Extend the existing B50 question-identity fixture instead of writing another transport harness. `a3564c_each_brief_separates_peer_and_user_questions` in `crates/agents/tests/launch/guidance.rs` asserts the conditional question instructions and native-input prohibition in each production role/MCP variant's delivered Brief, as amended by A5482a. No App is started for the peer exchange.

**A3564d the removed machinery has no callers or stored authority.** Policy: retain removal of custom-answer and permission machinery and preservation of the user’s vendor configuration. N5467d (`scenarios/local-data-retirement.md`, #5467) retires the pre-removal fixture, successful upgrade, pending-hop conversion and historical record preservation clauses. An obsolete store is refused without starting a program or granting authority; current native attention remains A3564a–c.

Contracts, generated bindings, runtime stores, event variants, App seam commands, CLI commands, MCP offerings, proof models and callers are removed together (policy). `a3564d_removed_question_methods_are_not_offered_or_dispatched` in `crates/rup/tests/mcp/` uses the real MCP/CLI dispatch and Daemon method lookup: the retired methods/tools in the retirement inventory are absent from discovery and calls fail as unknown, with zero effects. This is a contract probe, not only a source-text check. Regenerate `packages/contracts/generated/` from `crates/contracts`; do not hand-edit it. Preserve other caller identity, Reach and Terminal authority checks when moving shared code out of the deleted store (policy).

The Message contract touches M1 (no duplicate delivery), M2 (removing the final user wait), M4 (order), M5 (final states), M6 (no silent loss), M8 (removing bubbling), M9 (replay) and M10 (delivery); M3's removal belongs to #3563 and M7's receiver-gone behavior remains. Update `docs/messages.md`, Rust transitions, model, laws, proof runner and mutants together. Preserve the surviving laws and retire the obsolete bubbling law explicitly by name; do not keep a trivially true placeholder. V3/V7's blanket prohibition on deleting a law is superseded only for the behavior the owner removes here and in #3563; independent Contract review still applies. `just proofs` exits 0 and prints `ALL PROOFS CHECK`; the surviving law mutants still fail (policy: implementation review's proof observer). Retirement names are recorded below, not left as active proof obligations.

**A3564e the rendered intervention continues through the native tool.** Policy observer: at implementation head, use the isolated headless real-Daemon harness in dark mode at 1512×950 with ten Agents, long names and a visible seeded failure. Select a Workstream Door and a child, trigger a native question in the Door and a permission prompt in each with the fake vendor, answer through the requesting Terminal, and observe work continue. Child questions follow A5482a–c and require no answer in the child's Terminal. Open Inbox and timeline: their attention actions select the requesting Terminal; no removed answer view remains. Capture before/after with `just capture A3564a A3564e` under `artifacts/ux/<id>/`, including D2, D5 and D6 readings and the visible failure cause/action. Only Tokens style remaining App controls; every Check passing on main still passes. These are rendered observers, not layout assertions in UI tests. No images/videos are committed.

Policy: on the user's Mac at the implementation commit, compare plain Claude Code and an Agent in the same Project with the same login, settings and installed version. Ask a native question, answer it, and observe the same conversation continue; exercise a tool that prompts under those settings and verify the user's permission choice applies. If auto/allow rules skip that prompt in plain Claude Code, matching non-interruption in roundup is success; do not change settings to manufacture a prompt. Record commit, vendor version and outcomes on #3564, without credentials. This observes real vendor/native behavior; Linux fake-vendor evidence does not claim it. The specification run requires no Mac observation.

**A3564f CI prevents reintroducing the custom path.** Given any tracked source under `apps/desktop/src`, `crates/*/src` or `crates/contracts`, when it contains any forbidden literal in the retirement inventory, then a required CI lint or test exits nonzero and names each violating file/token. A clean scan exits 0. Include generated or untracked files only where the implementation's chosen scanner already treats them as source; the tracked boundary above is mandatory. Observe the scanner with a clean fixture and one row per forbidden token/path family, each independently failing with exit 1; unreadable/missing scan roots fail with exit 2 rather than a clean result. `a3564f_custom_question_guard_rejects_each_token` is the scanner's fixture test. Wire it into an existing required lint/test entry outside frozen loop machinery; no workflow, loop script or agent-prompt change is authorized. The scanner must not match its own token definitions; represent those definitions without a contiguous banned literal in scanned source (policy).

Policy: the implementation also scans all tracked non-frozen source, bindings, tests, docs, glossary and active scenarios for the retirement patterns below, removing or renaming each live occurrence and retaining old names only in explicitly labelled scenario retirement notes. A matching unrelated identifier is renamed with its callers and glossary entry while preserving behavior, not deleted merely to satisfy a search. Remove dead fixtures, CSS, imports, tests and seed data; adapt mixed observers to native intervention. Each removed test records its scenario retirement or the surviving test proving its remaining clause. This broad cleanup is not satisfied by deleting only the view.

## Retirement inventory (policy; old names appear here to identify removal)

Retirement patterns: case-sensitive `Decision`, `ask_user`, `Grant`, and case-insensitive `escalat`. CI-forbidden literals: `ask_user`, `DecisionCard`, `decision.answer`. The definitions here are scenario retirement notes, outside the guard's source roots.

Guard fixture matrix (each row is independent; the failing result includes the file and matched token):

| Fixture input | Exit |
|---|---:|
| Clean source in all three root families | 0 |
| `ask_user` in App source | 1 |
| `DecisionCard` in App source | 1 |
| `decision.answer` in App source | 1 |
| `ask_user` in a crate source | 1 |
| `DecisionCard` in a crate source | 1 |
| `decision.answer` in a crate source | 1 |
| `ask_user` in contracts | 1 |
| `DecisionCard` in contracts | 1 |
| `decision.answer` in contracts | 1 |
| Missing scan root | 2 |
| Unreadable scan root | 2 |

Remove `apps/desktop/src/decisions/` completely: AskCard, DecisionCard, FoldedLine, decisions.ts, permission.ts, fixtures, CSS and tests; remove connectedProject's decisions state and renderers in Inbox, Rail, timeline and folded lines. Remove Decision, Answered Decision, Failed answer, Prompt identity where exclusive to this path, Grant, Escalated question and exclusive Card kinds from `GLOSSARY.md`; remove references in Reach, Touch, measurement, Ask and Agent scope definitions without deleting their unrelated meaning.

Remove the `ask_user`, `decision_list`, `decision_answer` MCP tools, `rup agent ask`, `rup permission`, `agent.ask`, `agent.permission`, `decision.list`, `decision.answers`, `decision.capture`, `decision.answer`, `decision.revoke`, their type/event families, proof/stdin/App-seam plumbing used only by these answers, and Agent-on-Agent Decision answering. Remove the Brief's H14b guidance and all other custom question tool mentions, Decision notices and grant advice. Remove hooks that convert permissions/tool calls into Decisions, remembered Grant storage and roundup's permission reply synthesis. Keep native `AskUserQuestion`; no Agent may use it to answer another Agent. Delete bubbling timers/hops/pass handling and escalated-question state/reasons, retaining ordinary question Messages and replyTo.

Retire each whole scenario below by id/name, replacing its active text with a retirement note pointing to A3564a–f. Old historical observations may be retained only without active acceptance or dead-code instructions:

| File | Scenarios retired completely |
|---|---|
| Permission scenarios (canonical retired headings below) | H1 reply recording; H1b remaining observations; H2 opening; H3 answering; H4 proof/Reach; H5 reload; H6 Agent end; H7 Terminal clearing; H8 hook failure; H9 permission routing; H10 permission chain; H18 App proof; H21 Agent answers; H22 formatted args; H23 scopes and revoke |
| `scenarios/control.md` | H14 MCP question; H14b Brief question rules |
| `scenarios/ui-decisions.md` | U113 selected answer; U194 uncovered answers; U383 answer distinction; U434 Allow leads; U400 native-question Card; U406 custom-question Card; U3750 unavailable question; U3794 permission Card; U3795 folded answer/revoke |
| `scenarios/door-terminal.md` | U468a App question answer |
| `scenarios/messages.md` | B13 hops; B14 hop bound; B15 escalated question; B16 skipped hops; B17 bubble answer; B18 permission bubble exclusion; B31 end-of-bubble terminology; B38 Decision notice wait |
| `scenarios/daemon.md` | D13 atomic Decision publication |
| `scenarios/unfinished-input.md` | U2773d original custom-answer authority |
| `scenarios/journey.md` | J9 Decision-button audit |

Amend only the obsolete clauses in these mixed scenarios; retain their unrelated acceptance and observers:

| File | Clauses replaced/removed |
|---|---|
| `scenarios/agents.md`, `scenarios/awareness.md`, `scenarios/control.md` | A1/A2 native-request Status without a custom store; A4 normal state hooks; A11 custom tool offering; E1 old Brief tool; H13 custom clearing; H16 answer-path exclusions; H15 fixed state-event inventory if interception removal changes it |
| `scenarios/door-terminal.md`, `scenarios/ui-first-journey.md` | M16 Agent answers/answer keystrokes; U468 Door-answer records and old permission hook; U166 App permission response; U351 custom-store-backed needs-you fixture; retain selection, Status and continuation with native observers |
| `scenarios/ui-inbox.md` | U3770a custom-answer row source; U3770b quick answers/Open card; U3770c answer confirmation/fold/next-question; retain grouping, terminal attention and Retry |
| `scenarios/unfinished-input.md` | U2773a/b custom-answer category/note/settlement clauses; retain every remaining editable surface; no vendor-editor reconstruction |
| `scenarios/messages.md` | B10 escalated exception; B12 message.pass; B26 final-wait logging; B37 Decision notice fixture; B45 retired-tool inventory; B50–B52 bubbling/final-wait clauses; retain question inbox delivery, receipts, replay and identity |
| `scenarios/mcp.md`, `scenarios/lean-child-start.md`, `scenarios/plain-text.md` | M1/M4/M5/M7/M9/M11/M17 retired tools, Reach and acknowledgements; LC1–LC4/LC6/LC11 native question availability/custom tools; Q2/Q6/Q7/Q10 custom-question output |
| `scenarios/proofs.md` | V3's `m2_held_leaves_only_by_its_owner` escalated branch and `m8_escalation_terminates`; V4b's bubbling model/replay/mutant obligations; retain restart proof; coordinate all-hold law removal with #3563 |

All other citations in active scenarios, domain/architecture docs, `docs/permission-decisions.md`, `docs/control-channel.md`, `docs/messages.md`, evidence and fixtures are cleaned by the broad scan in A3564f. Mixed visual audits lose only the removed sites. Repeated ids in prose are not retained as live requirements. P3 becomes native attention/continuation with no Decision invariant; P11's replacement-question/draft clauses lose only the removed App form. The shared journey and harness data may be updated to native intervention under their allowed paths; no other frozen machinery is edited.

## Checks on origin/main (baselines, not implementation evidence)

1. `crates/agents/src/claude_code/profiles.rs`, `DOOR_TOOLS`, `DOOR_TOOLS_NO_MCP`, `SCOUT_TOOLS`, `SCOUT_TOOLS_NO_MCP` and `PROFILES` hold the current lean tool restrictions. `crates/agents/src/claude_code/launch.rs`, `Launcher::settings_json`, builds the permission hook.
2. `crates/agents/src/brief.rs`, `text` and `with_tools`, assemble role/MCP guidance. `crates/agents/tests/launch/guidance.rs`, `h14b_the_brief_carries_the_ask_user_rules`, proves the retired instructions.
3. `crates/rupd/tests/b50_note_inbox.rs`, `b50_an_inbox_question_preserves_its_message_and_reply_identity`, already proves question envelope/receipt identity; it does not prove the two-Agent reply exchange. `crates/agents/tests/inbox.rs`, `b50_a_question_carries_kind_and_reply_id_in_the_peer_entry`, proves encoding.
4. `crates/agents/src/decision.rs`, `Decisions::list`, `Shared::permission` and `Shared::ask`, hold the custom store/call lifetimes. `crates/contracts/src/methods.rs`, `METHODS`, declares its methods; the canonical retired headings below, H2–H10/H18/H21–H23, and `scenarios/control.md`, H14/H14b, hold the acceptance being retired.
5. `scenarios/messages.md`, B13–B18 and B50–B52, specify bubbling and inbox transport. `crates/messages/src/hops.rs`, `settle`, handles the chain; `scenarios/proofs.md`, V3 and V4b, and `docs/messages.md` hold its laws/model agreement requirements.
6. `docs/design-system.md`, **The checks**, defines D2/D5/D6; `scenarios/door-terminal.md`, U467/U468/U468a, and `scenarios/ui-inbox.md`, U3770a–c, hold the current intervention surfaces. `scenarios/agents.md`, A3507a–e, holds preservation of the user's setup.

Applicable gates (policy): P3 — can routine progress interrupt, or can native attention fail to lead to the requesting Terminal and continuation? Observe A3564a/e. P4 — does launch replace the user's setup or expose vendor parsing outside its Adapter? Observe A3564b and the Adapter diff. P9 — is an answer/prompt typed automatically, or does cached launch material change mid-Attempt? Observe zero answer writes and retained launch immutability. P11 — does removing the App form lose work on a surviving editable surface or reconstruct vendor input? Retain its affected navigation/draft observers. P1/P6 — can a stopped Door delete its Workstream or make another Agent inaccessible? Retain existing direct-selection and stopped-Door observers. Message safety/replay is A3564c/d's Contract observer. These gates cover changed paths, not unrelated product gaps.

## Finished-work retirement entries (policy)

**T5402 retired.** Completed engineering order #5402; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T5381 retired.** Completed engineering order #5381; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T3209 retired.** Completed engineering order #3209; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**U4983 retired.** Completed engineering order #4983; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**U3119a retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**U3119b retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**N9 retired.** Retired by N20 (`scenarios/project-store.md`): pre-release historical schema adoption and recovery are not required; current-schema persistence and transaction guarantees remain.

**N10 retired.** Retired by N20 (`scenarios/project-store.md`): pre-release historical schema adoption and recovery are not required; current-schema persistence and transaction guarantees remain.

**N11 retired.** Retired by N20 (`scenarios/project-store.md`): pre-release historical schema adoption and recovery are not required; current-schema persistence and transaction guarantees remain.

**U3748 retired.** Replaced by U3530a–c (`scenarios/ui-scrollbar-overflow.md`): scrolling activity replaces hover; overlay, containment and no-resize acceptance remains there.

**U3749 retired.** Replaced by U3530a–c (`scenarios/ui-scrollbar-overflow.md`): scrolling activity replaces hover; overlay, containment and no-resize acceptance remains there.

**H1 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H1b retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H2 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H3 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H4 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H5 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H6 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H7 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H8 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H9 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H10 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H18 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H21 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H22 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**H23 retired.** Retired by A3564a–f in this file: the user answers in the requesting Agent’s Terminal; roundup keeps no custom question/permission store, answer path or view.

**U3016a retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**U3016b retired.** Cost and token accounting were removed by #3574 and P14; U4454d (`scenarios/remove-time-timeline.md`) removes the remaining measurement collection and storage.

**U3016d retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**U3016e retired.** The Time view, including its weekly limit line, was removed by U4454a–b (`scenarios/remove-time-timeline.md`); its tests retired with it.

**U3016f retired.** The Time view, including its weekly limit line, was removed by U4454a–b (`scenarios/remove-time-timeline.md`); its tests retired with it.

**U3016g retired.** The Time view, including its weekly limit line, was removed by U4454a–b (`scenarios/remove-time-timeline.md`); its tests retired with it.

**U3016h retired.** The Time view, including its weekly limit line, was removed by U4454a–b (`scenarios/remove-time-timeline.md`); its tests retired with it.

**U3016k retired.** The Time view, including its weekly limit line, was removed by U4454a–b (`scenarios/remove-time-timeline.md`); its tests retired with it.

**U3016l retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**U3016m retired.** Measurement collection and storage were removed by U4454d (`scenarios/remove-time-timeline.md`); their tests retired with the code.

**A2961 retired.** Completed engineering order #2961; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**A2961b retired.** Completed engineering order #2961; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T4982a retired.** Completed engineering order #4982; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T4982b retired.** Completed engineering order #4982; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T3421a retired.** Completed engineering order #3421; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T3421b retired.** Completed engineering order #3421; retired after completion. Its behavioral scenarios and surviving test observers remain required.

**T3421c retired.** Completed engineering order #3421; retired after completion. Its behavioral scenarios and surviving test observers remain required.


## Questions go through the coordinating Agent

Work order: [#5482](https://github.com/saadshahd/roundup/issues/5482). This specification adds acceptance only; the Issue stays open in `Mode: implement` until its observers pass. Here “lead” means the Agent identified as the child's coordinator by existing Context/parent relationships, not a new role or public identifier. A Workstream child, scout and Subagent all follow this rule, including a nested child whose immediate coordinator is another Subagent. A root Agent or Door without a coordinator asks the owner itself. Per-Agent destinations come from Context/start text, never the role-shared Brief file (policy).

Scope (policy): existing Briefs, Context, Adapter observations, Digest composition and their callers/tests. A5482c narrowly amends B19/B21/B35's pushed Digest source/recipient/suppression rules; A5482a/b supersede B4699c's direct-to-user exception for children, including unresolved goal/taste choices and choices the user reserved. Update those scenario clauses in this PR. A3564b, native prompt authorization, existing Message/Route/Reach guards and delivery receipts remain unchanged. No replacement question store, timer, RPC, answer UI, permission delegation or Terminal-answer transport is authorized. The implementation may cross module directories only for these existing paths and their callers (policy).

**A5482a a child asks its lead through the inbox.** Given a Workstream Door and a child whose Context identifies that Door as its coordinator, when the child needs a choice to continue, then its Brief directs it to send the question and relevant choices to the coordinator as an ordinary `question` Message, await a `note` naming that Message in `replyTo`, and continue with that reply. It never directs the owner to answer in the child's Terminal or invokes `AskUserQuestion` for this choice. The lead receives the exact question, child identity and Message id in its inbox; the child receives the exact answer, answering identity and reply link in its inbox once and continues. Repeat the guidance cases for a scout, an ordinary Subagent, a nested child and MCP on/off; without MCP use the existing authenticated CLI Message route. The rule applies even when the question concerns a user-reserved choice. An Agent without a coordinator retains `AskUserQuestion` for its own user questions, and so does a nested Mode, whose Context says "Ask: the user" though it has a parent (A7494b; policy: Brief/model compliance).

Observers: extend `a3564c_each_brief_separates_peer_and_user_questions` in `crates/agents/tests/launch/guidance.rs` with `a5482a_each_brief_routes_user_questions_by_coordinator`, checking delivered guidance and Context destinations for the cases above without adding per-Agent Brief bytes. Extend the existing fake-vendor inbox harness in `crates/rupd/tests/b50_note_inbox.rs` with `a5482a_child_question_gets_a_lead_reply_and_continues`: launch the child through production seams, script its authenticated public Message call, deliver through both inboxes and transcript receipts, and assert exact identities/content, one delivery each, continued child work, zero child `AskUserQuestion` calls and zero roundup-authored Terminal answer bytes. Scripted model actions prove wiring, not live-model obedience (policy).

**A5482b the lead asks the owner only for a choice it cannot make.** Given the same child and lead, when the lead receives a question whose answer the current order already supplies or whose choice is within its delegated authority, then its Brief says to answer with a `note` reply and ask the owner nothing. When instead the question requires a choice explicitly reserved to the owner or an unresolved goal/taste choice, the lead asks through `AskUserQuestion` in its own Terminal, receives the owner's native answer there once and sends the child a `note` with that answer and the original question's `replyTo`. The child receives it and continues without the owner opening or typing in the child's Terminal. A lead that itself has a coordinator sends the unresolved question there by A5482a; the first Agent without a coordinator asks the owner. These are new ordinary Messages, not automatic forwarding of the child's Message or revival of bubbling (policy).

Observers: `a5482b_lead_brief_answers_or_asks_in_its_own_terminal` in `crates/agents/tests/launch/guidance.rs` checks both instructions, including preservation of explicit user limits. `a5482b_owner_answers_only_in_the_leads_terminal` extends A5482a's fake-vendor fixture with a reserved choice: assert the lead's one native question, user-origin input only to the lead, one linked reply and the child's continuation, with zero child native questions, zero child answer input and zero Agent-authored answer input to either Terminal. The authorized-answer case remains A5482a's fixture; model selection between the two cases is policy. Keep `a3564a_native_prompt_accepts_only_user_input` and A3564b's setup observer as regression checks: even an unexpectedly opened child native prompt cannot be answered by the lead; tool permission prompts still belong to the user in the child's Terminal.

**A5482c a plain-text question at turn end reaches the lead.** Given a child with a live Attempt and coordinator, when it finishes a turn with final assistant text but sends no `question` Message in that turn, then the next eligible Digest to the coordinator includes that final text in `last` instead of an older Message or a Status label. This applies to all final assistant text, without a Daemon question classifier or a requirement for a trailing question mark. The Adapter supplies the completed turn's assistant text through its existing observation seam; no code outside the Adapter parses vendor records, tool results or Terminal screens. B19's 120-byte/512-byte limits remain: a multiline or oversized reply has an explicit `[cut]` marker. The lead's Brief treats a question in this text as needing the same answer/escalation as A5482a/b; before deciding from a cut excerpt it obtains the complete final reply through existing authorized `terminal.read`/`terminal.search` tools. It replies by ordinary `note` to that child; there is no invented question id or `replyTo` to a nonexistent Message. The child receives the answer through its inbox and continues without native questioning or owner input in its Terminal. These runtime outcomes are asserted by the observer below; the lead's interpretation of free text is policy.

This is an explicit exception to B19's Message-only source, not permission to scrape Terminal output into every Digest. For a non-Door coordinator the fallback envelope is pushed as an ordinary inbox `note`, following B43's existing any-parent notification path; this narrowly extends B21's pushed recipients, never B20's `agent.digest` authorization or tool offering. A new final text is news under B35 even on an idle transition; replay of the same completed turn makes no duplicate Digest. A turn with an explicit `question` Message uses A5482a and produces no second question fallback. B21/B22's batching, stopped-Door retention and bounds, B49's separate ended-Attempt summaries, Route/Reach authorization and P9's no-start-on-restart rule remain (policy). Final text that asks the user nothing remains routine progress, never native attention or a reason to ask the owner. A7180 amends this: final text that asks the user something makes its Agent `needs-you` by the rules of `scenarios/stop-needs-you.md`, though it is no native request; the lead still answers by an ordinary `note`, which the child takes at its prompt (A7180c).

Observer: `a5482c_plain_text_question_reaches_the_lead_and_gets_an_inbox_answer` in `crates/rupd/tests/b50_note_inbox.rs` reuses A5482a's fake-vendor/real-Daemon fixture. Complete a live child's turn with `Should I publish three pages or five` and no Message, assert the Digest's exact final text and child identity, script the lead's ordinary `note` answer and assert inbox receipt and continuation. Include a multiline/over-120-byte final reply whose choice is beyond the excerpt: assert the marked bound, an authorized lead read returning the complete choice before its reply, and no silent substitution of an older Message. Replay the completed-turn observation and idle edge and assert no duplicate fallback; an explicit-question turn has no fallback, and an ordinary final statement causes no native attention, and a final text that asks shows the child `needs-you` with A7180's label, never a native question (`native_requests` refuses a child's native question only). Assert zero child native-question calls and zero Terminal answer writes throughout. Use `a5482c_non_door_coordinator_receives_the_fallback` in the existing `crates/messages` Digest fixtures to assert the non-Door recipient and note envelope without starting another vendor; B20's refusal for non-Doors remains. Extend existing Digest unit fixtures for bounds/suppression only where this integrated observer cannot prove them; no new transport harness or expensive duplicate role runs (policy).

**A5482e every Engine's final text reaches the lead.** A5482c holds for Codex, OpenCode and agy too. The text is read where the vendor gives it: Codex's `Stop` hook (`last_assistant_message`), OpenCode's session when it goes idle (the plugin's `session.idle` signal) and agy's Done line in its Terminal status, which holds the first line only. The text and the end of the turn come over two ways in either order; the turn is told once, when both are here. A child that says `done` after each turn is told each time its final text is new. Tests: `a5482e_a_child_done_again_with_new_last_words_is_told_again`, `a5482e_a_turns_last_words_complete_it_whichever_comes_first_words_or_rest`, `a5482e_words_of_a_turn_that_never_rests_are_told_at_the_next_hook`, `a5482e_agys_done_line_completes_its_turn`, `a5482e_the_plugin_tells_a_sessions_last_answer_once_when_it_rests`.

**A5482f a report after a Daemon restart is told.** Given a Claude Code turn whose `UserPromptSubmit` no Daemon heard, when its `Stop` comes, then it counts as a turn of its own and its final text is news to the lead, never taken for the turn told before. A new Daemon counts a run's Status revisions from 1 again; what an earlier Daemon told at a higher one holds no report back. A child whose program ended with the earlier Daemon is no news at the reopen (DCL10 (a)). Tests: `a5482f_a_turn_whose_start_no_daemon_heard_ends_as_a_turn_of_its_own`, `a5482f_a_report_after_a_restart_is_told_though_revisions_start_again`, `dcl10a_a_child_that_ended_with_the_last_daemon_is_no_news_at_reopen`.

**A5482g an accepted report is told once.** Given a child whose `message_report` roundup accepted in its current Attempt, when the parent gets the next note, `[digest]` entry or error note about that child, then `last` is the first line of the report's `result`, followed by `(then: <the last it would have had>)` when that differs, and no later entry repeats it. The newest report counts once for each parent, also across a Daemon restart. Without it a child that ends its turn with a bare `Done.` hides the report it gave before, and a note equal to the one before it is taken for a repeat (B5763). A note to a Door stays quiet or waking as DTC2 says. Tests: `a5482g_an_accepted_report_is_told_once_with_the_next_note`, `dsg4a_a_child_that_fails_after_its_report_is_told_with_the_report`.

### A5482 regression checks on origin/main

1. `crates/agents/tests/launch/guidance.rs`, `a3564c_each_brief_separates_peer_and_user_questions`, holds the current all-role native-question instruction; amend its expectation for coordinator routing, preserving the prohibition on answering another Agent's native prompt.
2. `crates/rupd/tests/b50_note_inbox.rs`, `a3564c_two_agents_exchange_a_question_and_reply_without_a_view`, holds the existing authenticated question/note inbox exchange; extend its harness for A5482a/b rather than introducing delivery machinery.
3. `scenarios/messages.md`, **B19 the envelope**, **B21 pushed on change**, **B35 an idle and working flip is not news**, and **B49 a child's end note carries only its own summary, at most 600 bytes**, hold Digest source, bounds and suppression. A5482c is the narrow live-turn exception; B37 is error recovery, not the idle Digest contract.
4. `scenarios/messages.md`, **B4699c report a block to the Door**, holds the direct-to-user exception superseded here. `crates/agents/src/brief.rs`, `DOOR` and `ASK_RULE`, hold the instructions that must agree.
5. `scenarios/native-questions.md`, **A3564a the user answers in the requesting Agent's Terminal** and **A3564b native permissions keep the user's configuration**, hold native input authority and permission configuration. Keep their observers for native requests; routing a Message grants no permission or Terminal input authority.

Applicable gates and observers (policy): P1 — does resolving a child's question make the owner address the child? A5482a/b/c require lead-only resolution. P3 — does routine progress or a child question raise a native request? A5482a/c require none; only the lead's unresolved user question or an actual permission prompt makes a native request. A7180 adds one `needs-you` source: a stop whose last message asks the user, child included. P4 — does vendor parsing escape the Adapter or gain a fourth seam? Inspect the A5482c Adapter diff and its fake-vendor observer. P9/P10 — are answers typed into Terminals, Agents started without authorization, mutable identities put in shared Brief files, or batches split into extra turns? A5482a/b's input counts and the retained launch/Brief/batching observers apply. P11 — does a Message write to live vendor input? All three observers require zero answer keystrokes. This changes the first journey's Intervene path for questions only: the owner answers in the lead's Terminal; child permissions and optional direct access retain A3564a/b. It claims no new UI or complete journey audit.
