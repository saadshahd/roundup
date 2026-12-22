# An Agent's spawn whose order lacks `kind` is told to add it (SOK1)

Module: `crates/agents` (`src/order.rs`, `src/spawn.rs`). Id: SOK1. Work order: [#11803](https://github.com/saadshahd/roundup/issues/11803), from a report on 2026-12-22. Refines O1 (`scenarios/orders.md`) and SPR1 (`scenarios/spawn-one-refusal.md`); adds no RPC, contract type or domain term (Agent, Order: `GLOSSARY.md`).

## Checks on main

1. `crates/contracts/src/agent.rs`, `Order`: tagged by `kind`, `work` or `clarification`; a Work order without `kind` fails to parse.
2. `scenarios/spawn-one-refusal.md`, **SPR1**: a refusal for a missing `role` or `order` names what to pass.

## Scenarios

**SOK1 a spawn whose `order` lacks `kind` is refused saying to add it.** Incident 2026-12-22: an Agent called `agent.spawn` with `role` `job` and `order` `{"title":…,"ask":…,"done":…,"limits":[…]}`; the call failed ``invalid params: missing field `kind` (code -32602)``, which named no value for `kind` and did not say that `order` is the field it belongs to, so the Agent could not fix the call. Policy: no RPC, contract or error-code change, the code stays INVALID_PARAMS, `kind` is not made optional and no shape is guessed into a Work order (O1 holds: exactly one of Work or Clarification). Given an Agent's `agent.spawn` (and `rup agent spawn`) whose `order` is an object with no `kind`, when the Daemon refuses it, then the refusal is INVALID_PARAMS and its message names `order.kind` as required with its two values `work` and `clarification`, and shows one example, `{"kind":"work","ask":"…","limits":[]}`; no Agent, row, folder or branch starts. Given an `order` with a valid `kind`, the call is accepted as before. A spawn that also lacks `role` is refused once, naming `role` and `order.kind` together (SPR1). The `agent.spawn` tool text says `order` takes `kind`. Tests: `sok1_an_order_without_kind_is_refused_naming_kind_and_its_values` (`{"role":"job","order":{"ask":"x","limits":[]}}`: INVALID_PARAMS, message holds `order.kind`, `work`, `clarification`; nothing started), `sok1_an_order_with_kind_is_accepted` and `sok1_a_spawn_missing_role_and_order_kind_names_both_in_one_refusal`, in `crates/agents`, over the in-process spawn with an Agent actor and no real `claude`; `sok1_the_spawn_tool_describes_order_kind` in `crates/rup/tests/mcp.rs`.
