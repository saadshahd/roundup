# A refused opencode Model names the provider the Engine does not list (#12911)

Module: `crates/agents` (`opencode/models.rs`, called from `check_listed` of `models.rs`). Ids: UP12911a, UP12911b. Work order: [#12911](https://github.com/saadshahd/roundup/issues/12911). Terms: Agent, Door, Engine, Model (`GLOSSARY.md`). Principles: P7, P11. Adds no RPC method.

A Door called `agent.spawn` for the opencode Engine with `model: "openrouter/z-ai/glm-5.3:free"`. The Engine's read listed ids of `google-ai-plan`, `ollama`, `opencode-go` and `opencode` only, so the call was `INVALID_PARAMS` (M12, RC10262b). The refusal is correct, since `openrouter` is not configured on that machine, but the message gave a flat list of 25 ids and never said that the whole provider was missing, so the Door could not tell a typo from an unconfigured provider.

## Checks on main

1. `scenarios/models.md`, **M12**: an id the Engine does not list is `INVALID_PARAMS` naming it and the ids offered; nothing starts.
2. `scenarios/refusal-causes.md`, **RC10262b**: the message adds why the list is short while the read has not ended or failed.

**UP12911a a Model of a provider the Engine does not list says so.** Refines M12 and RC10262b. Given `agent.spawn`, `rail.startDoor`, `project.setModels` or any other check of a Model against the opencode Engine, when the Model is `<provider>/<name>` and no listed id starts with `<provider>/`, then the call is `INVALID_PARAMS` whose message keeps the M12 text (the id and the ids offered) and adds `provider "<provider>" lists no Model; providers listed: <providers>`, the providers in the order of their first listed id, so `openrouter/z-ai/glm-5.3:free` is refused with `provider "openrouter" lists no Model; providers listed: google-ai-plan, ollama, opencode-go, opencode`. The line is absent while the list is the built-in stand-in (RC10262b says why that list is short instead). Nothing starts. Test: `up12911a_an_unlisted_provider_is_named_in_the_refusal`, in `crates/agents/src/models.rs`, asserting the code, the id, the offered ids and the provider line.

**UP12911b a listed provider with an unlisted name, and an id with no provider, keep the plain refusal.** Given the same checks, when the Model is `opencode-go/glm-9` (a listed provider, no such name) or `glm-5.4` (no `/`), then the call is `INVALID_PARAMS` with the M12 text and no provider line, and a listed id such as `opencode-go/glm-5.4` is still accepted. Test: `up12911b_a_listed_provider_or_a_bare_id_gets_no_provider_line`, in `crates/agents/src/models.rs`.

Not wanted: accepting an unlisted provider's id, guessing a near id for the Door, a shorter offer, or a change to `models.list`. Policy: the wording after the two quoted fragments is the builder's. No visual change.
