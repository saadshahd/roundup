# A refused connection to a Project's Daemon names what failed (CR11076)

Module: `apps/desktop/src-tauri` (`daemon.rs`, `projects.rs`). Ids: CR11076a. Work order: [#11076](https://github.com/saadshahd/roundup/issues/11076). Terms: Daemon, Project, Terminal (`GLOSSARY.md`). Principles: P7, P11. Adds no RPC method, App seam command or contract change.

## Checks on main

1. `apps/desktop/src-tauri/src/daemon.rs`, `Secret::connect`: opens the App's extra connection to a Project's Daemon socket and maps an IO failure with `RpcError::internal`, so the message is the OS text alone.
2. `apps/desktop/src-tauri/src/projects.rs`, `link_read`, the events subscription, the Terminal output stream and the request intake: each reaches the Daemon through `Secret::connect`.
3. `scenarios/app-startup-failures.md`, **S5810c**: startup failures already name their operation and cause; this extends that to a running Project.

**CR11076a a refused connection to a Project's Daemon names the Project and the operation.** Given an open Project whose Daemon has gone away (its socket path exists and refuses connections), when the App opens its events subscription, a Terminal output stream, its request intake or a link read, then the failure the user sees names the Project (its S10 display name, never its absolute path), the operation that failed, and that its Daemon is not running, with the OS cause after them. It is never the bare OS text `Connection refused (os error 61)`. The call returns `INTERNAL` as before, and no other Project's connection changes. Policy: no retry, no Daemon restart and no Model turn is added; the Project keeps its row and the user restarts it by the existing Reopen. Test: `cr11076a_a_refused_daemon_connection_names_project_and_operation`, in `apps/desktop/src-tauri/tests/app.rs`, table over the four operations against a socket path with no listener, asserting each message contains the Project name and operation, omits the parent-path sentinel, and is not equal to the OS text.
