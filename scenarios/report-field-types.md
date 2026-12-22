# A report's delivery may be a number and a refused confidence names its shape (RDT)

Module: `crates/contracts` (`message.rs`, `ReportParams`, `ResultConfidence`), `crates/rup` (`src/mcp/`). Terms: Agent, Result report, Work order (`GLOSSARY.md`). Specification for #11978 (three `message.report` calls by Agent 13 on `mvp-referee` failed: `delivery` sent as the integer `1` gave `invalid type: integer 1, expected a string`; `confidence` sent as the string `"medium"` gave `expected struct ResultConfidence`; `delivery` 107 gave `expected delivery 77`). Ids: RDT1, RDT2. Contract change (rule 4): `ReportParams.delivery` also takes a JSON integer; every caller changes in the same PR. Laws M1 to M10 untouched.

## Checks on main

1. `crates/contracts/src/message.rs`, `ReportParams.delivery` (a `String`) and `ResultConfidence` (its `expecting` text).
2. `scenarios/report-names-its-delivery.md`, heading **RN10730b**: a wrong delivery already names the delivery the Work order expects; the third failure of #11978 needs no change.

## Scenarios

**RDT1 a delivery sent as a number is the delivery of that id.** Given an Agent with an open Work order whose delivery is 77, when it calls `message.report` with `delivery` as the integer `77` or the string `"77"`, then both are accepted and recorded against the same delivery, and the generated schema of `delivery` allows an integer or a string. Given `delivery` as `1.5`, a negative integer, `true` or `null`, then the call is `INVALID_PARAMS` naming `delivery`, and nothing is stored. Tests: `rdt1_a_report_delivery_given_as_an_integer_is_recorded` and `rdt1_a_report_delivery_that_is_no_id_is_refused` in `crates/rupd/tests`, over an in-process Daemon and the fake `claude`; the `message.report` snapshot of `crates/rup/src/mcp/c4_policy.rs` moves with the schema.

**RDT2 a refused confidence names the object it wants.** Given a `message.report` whose `confidence` is a string (`"medium"`), a number or an array, when the call is validated, then the error reads `invalid params: confidence must be an object {"level": "medium" or "low", "reason": text}`, never `expected struct ResultConfidence`, and nothing is stored. A `confidence` object missing `reason` names `reason`. Test: `rdt2_a_refused_confidence_names_its_object_shape` in `crates/rupd/tests`, with one case per example above.

Observer (policy): `cargo nextest run -p rupd rdt`; exit 0 means every then-clause holds.
