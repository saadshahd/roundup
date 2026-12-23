# A cap names its field, and an absent MCP server names the CLI (AX11690)

Module: `crates/contracts` (`text.rs`, `error.rs`), `crates/rup` (`cli`, `mcp`), `crates/agents` (the Agent's start context). Terms: Agent, Result report (`GLOSSARY.md`). Specification for [#11690](https://github.com/saadshahd/roundup/issues/11690) (an Agent found no roundup MCP tools and fell back to `rup`; `rup message report` then refused its result and caveat text with `must be at most 256 bytes (INVALID_PARAMS)`, naming no field, and neither `rup help` nor the order stated the cap). Ids: AX11690a, AX11690b, AX11690c. Policy: no RPC method or Message kind changes; the caps themselves stay as they are.

## Checks on main

1. `crates/contracts/src/error.rs`, `Error::TextTooLong`: the message `must be at most {0} bytes` that AX11690a extends.
2. `crates/contracts/src/message.rs`, `Report` params (`result`, `next`, `caveats`): the `Text<N>` caps.
3. `scenarios/cli.md`, headings **I10569b** and **I10767**: `rup help message report` and its flag examples, which AX11690b extends.

## Scenarios

**AX11690a a refused length names its field and its cap.** Given `message.report` whose `caveats` holds an entry of 1025 bytes (RCL1 keeps 1024), or whose `result` exceeds its cap, when the Daemon refuses it with `INVALID_PARAMS`, then the error text names the field (and the entry's index for a list) and the byte cap, as `invalid params: caveats[0] must be at most 1024 bytes` (RCL2's text), and no report is stored. The same holds for every contract field typed `Text<N>`. Given an empty field, then the error names the field too. Tests: `ax11690a_a_long_caveat_names_its_field_and_cap`, `ax11690a_a_long_result_names_its_field_and_cap` (`crates/rupd/tests`, over an in-process Daemon), `ax11690a_a_text_field_error_names_the_field` (`crates/contracts`, the error text `rpc::params` prefixes with the path).

**AX11690b help states each argument's cap.** Given `rup help message report`, then `--result`, `--next` and `--caveat` each print their cap in bytes beside the argument, and the same holds for every `rup` argument whose contract type is `Text<N>`. Given a Job's delivered report hint (SCL9784), then it states the caps for `result` and `caveats`. The cap printed is the one in `crates/contracts`, read from the type, never copied by hand. Tests: `ax11690b_report_help_states_each_cap`, `ax11690b_every_text_argument_help_states_its_cap` (`crates/rup/tests/cli.rs`), `ax11690b_the_report_hint_states_the_caps` (`crates/agents/src/rail/report_hint.rs`).

**AX11690c an Agent without the MCP server is told to use `rup`.** Given an Agent started without the `roundup` MCP server (`brief::text` called with `mcp` false), when its start context is built, then the context holds one line saying the roundup MCP tools are absent and that the same actions run as `rup <noun> <verb>` (`rup help` lists them). Given the server is present, then the line is absent. Tests: `ax11690c_a_start_context_without_mcp_points_to_rup`, `ax11690c_a_start_context_with_mcp_has_no_such_line` (`crates/agents`).

Observer (policy): `cargo nextest run -p contracts -p rup -p agents -p rupd ax11690`; exit 0 means every then-clause holds. Where the MCP state is read from at start is the implementing PR's finding; it names the source in its body.
