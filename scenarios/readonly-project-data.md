# A read-only Project database is reported as a permission fault (S9313)

Acceptance for #9313; module: `crates/storage`, with the first line read in `apps/desktop/src-tauri`. Journey stage: Enter. Extends S5810a and S6123a; it changes neither which local data N5467b refuses, nor the RPC contract, nor how or when rupd starts. It specifies reporting and preservation, not repair, migration or automatic deletion.

**S9313a a Project database that cannot be written says so and keeps the data.** Given a Project whose `project.db` (or its data folder) the user cannot write, so that opening it fails with SQLite's `attempt to write a readonly database`, when `storage::connect` opens that folder, then the error names `project.db` and states that the file or folder is read-only, with the path to make writable; it does not contain `To start fresh` or any instruction to delete the folder, and the database file's bytes are unchanged afterwards. Every other open failure keeps its existing text, including the delete instruction for incompatible data (N5467a). Asserted by planned unit test `s9313a_readonly_project_database_is_reported_without_a_delete_instruction` in `crates/storage/src/project.rs`: a real `project.db` built by `connect`, made read-only with filesystem permissions, then reopened; the text names the permission fault, holds no `To start fresh`, and the bytes before and after are equal. Policy: the cause is decided from the SQLite error code (`SQLITE_READONLY`), never by matching message text.

**S9313b the App's first line leads with that fault.** Given the refusal of S9313a, when the App's Daemon launcher opens the Project, then the first line of the returned error holds the read-only text of S9313a and the Project's name (S5810a), and the whole rupd stderr tail follows unchanged (S6123a). Asserted by planned test `s9313b_readonly_project_first_line_names_the_permission_fault` in `apps/desktop/src-tauri/tests/project_opening/mod.rs`, using real rupd on isolated data with a read-only `project.db`. Policy: the full text stays in `shell.log` as S5810a requires.

## Checks on main

1. `apps/desktop/src-tauri/src/daemon.rs`, `s6123a_first_line_leads_with_the_last_stderr_line`: the first-line rule is unchanged.
2. `scenarios/app-startup-failures.md`, heading **S5810a a refused startup Project explains itself**: incompatible data still shows its refusal and delete instruction.
3. `scenarios/local-data-retirement.md`, heading **N5467a older local data is refused before loading**: the incompatible-data refusal and its text stay.

Validation: `loop/rules.sh vocab` and `loop/rules.sh scenario-ids` exit 0; implementation runs `just ready` and the two named tests.
