# An Agent's refused spawn names every missing field at once (SPR1)

Module: `crates/agents` (`src/order.rs`, `src/spawn.rs`). Id: SPR1. Work order: [#11561](https://github.com/saadshahd/roundup/issues/11561), from a report on 2026-12-21. Refines DCL9 (`scenarios/door-closed-loop.md`) and O8 (`scenarios/orders.md`); adds no RPC, contract type or domain term (Agent, Job, Consult, Mode, Order: `GLOSSARY.md`).

## Checks on main

1. `crates/agents/src/order.rs`, `check_role`: an Agent's spawn with no `role` is refused with INVALID_PARAMS, no program starts; `scenarios/door-closed-loop.md`, **DCL9**.
2. `crates/agents/src/order.rs`, `order_of`: an Agent's spawn with a `prompt` and no `order` is refused with INVALID_PARAMS, no program starts.

## Scenarios

**SPR1 a refused spawn names every missing field at once.** Incident 2026-12-21: an Agent called `agent.spawn` with `cwd`, `model`, `prompt` and `name`; the refusal named only the missing `role`, and the retry with `role` set was refused again for the missing `order`, so the Agent paid two refused calls for one mistake. Given an Agent's `agent.spawn` that lacks `role` and lacks an `order` (the `prompt` is the working detail, never the order), when the Daemon refuses it, then there is one INVALID_PARAMS refusal whose message names both `role` (with `job`, `consult` and `mode`) and `order` (with the ask, the done condition and the limits), and no Agent, row, folder or branch starts. Given a spawn lacking only one of them, the refusal names that one and no other, as before. Given `role` `mode`, which keeps a first prompt and takes no `order` (A7494a), the refusal never names `order`. A user's spawn is unchanged: `role` stays refused for it (DCL9), and a `prompt` stays its work order (O8). Tests: `spr1_a_spawn_missing_role_and_order_names_both_in_one_refusal`, `spr1_a_spawn_missing_one_field_names_only_it`, `spr1_a_mode_spawn_is_never_asked_for_an_order`, in `crates/agents`, over the in-process spawn with an Agent actor and no real `claude`.
