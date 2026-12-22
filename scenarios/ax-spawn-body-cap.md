# agent_spawn states its order-text cap (AX11817)

Module: `crates/rup` (`src/mcp/agent_tools.rs`), `crates/agents` (`src/order.rs`, `src/context_fit.rs`). Terms: Agent, Door, Order, Pad (`GLOSSARY.md`). Specification for [#11817](https://github.com/saadshahd/roundup/issues/11817) (a Door put a settled work order in `prompt`; `agent_spawn` refused it with `body must be 1 to 8192 bytes; the order text is 12160 bytes, 3968 over`, a cap its tool description never stated). Id: AX11817. Policy: the cap and the refusal text stay as they are; only the offered description changes.

## Checks on main

1. `crates/agents/src/order.rs`, `check_fits`: the refusal that sums the Order, `prompt`, pin line and report hint against `context_fit::MAX_BODY_BYTES`.
2. `crates/rup/src/mcp/agent_tools.rs`, `agent_spawn`: the description that names the `title` and `ask` caps but not this one.
3. `scenarios/ax-limits-and-absent-mcp.md`, heading **AX11690b**: the rule that a cap is read from its type, never copied by hand.

## Scenarios

**AX11817 the spawn tool states the order-text cap and where longer detail goes.** Given the `agent_spawn` tool an Agent is offered, when its description is read, then it states the byte cap on the whole order text, says the cap counts `prompt` plus the `order` fields (`ask`, `done`, `limits`) together, and says that detail beyond it belongs in a Pad the `prompt` names. The cap printed is `context_fit::MAX_BODY_BYTES`, read from the constant, never copied by hand. Given an `agent.spawn` whose order text exceeds the cap, then the refusal is unchanged (`INVALID_PARAMS`, no Agent started). Tests: `ax11817_the_spawn_description_states_the_order_text_cap` (`crates/rup/src/mcp/agent_tools.rs`), `fpc4_a_refused_spawn_names_the_size_of_the_order_text` (`crates/agents`, existing).

Observer (policy): `cargo nextest run -p rup -p agents ax11817 fpc4`; exit 0 means every then-clause holds.
