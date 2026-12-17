---
name: to-spec
description: "Turn the current conversation into a spec and publish it to the project issue tracker: no interview, just synthesis of what you've already discussed."
disable-model-invocation: true
---

Turn a request or work order into scenarios in `scenarios/*.md` following `.agents/builder.md` (Spec recipe) and `.agents/data/work.md`.

## Process

1. **Explore & align vocabulary.** Read the target `scenarios/*.md` file, `GLOSSARY.md`, and relevant `docs/adr/`. Check existing scenarios so new IDs (`<area><Issue#><letter>`) stay unique (`loop/rules.sh scenario-ids`).
2. **Research reuse first (`AGENTS.md` rule 9, L116).** Before specifying any new module, UI pattern, parser, protocol, store, or clock helper, check `package.json`, `Cargo.toml`, and platform APIs, then research at least two maintained external libraries (with source links, release/maintenance evidence, and specific rejection reasons if custom code is needed).
3. **Write bounded given/when/then clauses.**
   - Head each scenario `**<id> <name>.**` (state the result, never the incident).
   - Every `then`-clause names the test (`<id>_...` or `test_<id>_...`) that will assert it, or is marked `policy`.
   - Every check/reference cites a file and function/test/heading on `origin/main` (no line numbers).
   - Script/CLI tables give one row per failure with its exit code.
   - Express prerequisites as native GitHub `blocked_by` Issue dependencies, never scheduling tables in `scenarios/`.
4. **Verify.** Run `loop/rules.sh vocab` and `loop/rules.sh scenario-ids`. When editing a work Issue body, validate with `python3 loop/orders.py check <file>`.
