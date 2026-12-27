# A refused Todo owner names the bad id and shows an Extension owner (OW1, OW2)

Module: `crates/rupd` (`route/gates.rs`), `crates/rup` (`todo assign` help, `api describe`). Ids: OW1, OW2. Work order: [#9478](https://github.com/saadshahd/roundup/issues/9478). Principles served: P11 (`PRINCIPLES.md`). Amends T16/T17 (`scenarios/todos.md`) and HU3 (`scenarios/hum.md`).

Decided (policy): the Issue's first ask is met by SD1–SD4 (`scenarios/spawn-extra-dirs.md`): a parent passes extra directories at spawn and no Agent answers another Agent's vendor prompt (A3564a, #7627, ST4 stand). Its second report asks that the error name the bad id; a bare directory name is not accepted, since an Extension's Actor id is `ext:<dir>` everywhere else.

**OW1 a refused owner names why.** Given Extension `hum` on in the Project and granted `todos.own`, when a caller sends `todo.assign` or `todo.create` with `owner {kind: "ext", id: "hum"}`, then the call is `INVALID_PARAMS` and its message names the id `hum`, says no Extension has that id, and offers `ext:hum` when an Extension with directory `hum` exists. With `owner {kind: "ext", id: "ext:hum"}` the owner is set (HU3). Given `hum` on but not granted `todos.own`, then the message names `hum` and `todos.own` as the missing grant, never the id. An unknown Extension id with no near match names the id only. Tests (`crates/rupd/tests/`): `ow1_a_bare_extension_dir_is_refused_naming_ext_hum`, `ow1_an_ungranted_extension_owner_names_the_missing_grant`, `hu108_the_skill_example_owner_is_accepted`.

**OW2 the help shows an Extension owner.** Given `rup todo assign --help` and `rup api describe todo.assign`, then each prints an Extension owner example, `{"kind":"ext","id":"ext:<dir>"}`, beside the user and Agent forms. Tests (`crates/rup/tests/`): `ow2_todo_assign_help_shows_an_extension_owner`, `ow2_api_describe_todo_assign_shows_an_extension_owner`.

## Checks on origin/main

1. `scenarios/todos.md`, **T16** and **T17**, and `crates/rupd/src/route/gates.rs`, `require_owner`, hold the owner check this refines.
2. `crates/rupd/src/extensions/node.rs`, `node_id`, holds the `ext:<dir>` Actor id.
3. `scenarios/spawn-extra-dirs.md`, **SD1**–**SD4**, hold the first ask.
