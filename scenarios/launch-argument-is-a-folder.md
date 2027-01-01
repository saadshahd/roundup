# A launch argument that is not a folder opens no Project (LA13510)

Module: `apps/desktop/src-tauri` (`run.rs`, `launch.rs`). Ids: LA13510a–LA13510b. Work order: [#13510](https://github.com/saadshahd/roundup/issues/13510). Terms: Project (`GLOSSARY.md`). Principles: P7, P11. Adds no contract, RPC method or Token.

Measured 2026-12-31: running the App's binary with `--version` reported "not an absolute path to a directory: /Users/saad.shahd/repos/moo.md/--version", a Project open failing on the flag joined to the shell's folder.

## Checks on main

1. `apps/desktop/src-tauri/src/run.rs`, `run`: takes the first argument that holds no `://` as the startup Project folder, whatever it is.
2. `apps/desktop/src-tauri/src/launch.rs`, `second_launch`: joins the first argument that holds no `://` onto the second launch's folder and delivers it as a `NativeOpen::Project`.

**LA13510a an argument that starts with `-` is never a folder.** Given a launch (first or second) whose first argument starts with `-` (`--version`, `-h`), when the App reads its arguments, then no Project open is requested for it and no "not an absolute path to a directory" failure is reported; a second launch still shows and focuses the existing window. Tests: `la13510a_a_dash_argument_opens_no_project` (`apps/desktop/src-tauri/src/launch.rs`, table over `--version` and `-h` at a first and a second launch, asserting no `NativeOpen::Project` is delivered and no failure is reported).

**LA13510b a folder argument still opens its Project.** Given a first or second launch whose first argument is a relative or absolute existing folder, when the App reads its arguments, then that folder opens as before, relative to the launch's folder. Tests: `la13510b_a_folder_argument_still_opens_its_project` (`apps/desktop/src-tauri/src/launch.rs`, asserting one `NativeOpen::Project` with the canonical path).
