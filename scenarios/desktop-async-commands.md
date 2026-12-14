# Desktop: shell commands do no file or process work on the main thread (U8894a–U8894c)

Module: `apps/desktop/src-tauri/src/` (`commands.rs`, `feedback.rs`, `projects.rs`) and `apps/desktop/src-tauri/tests/`. Ids: U8894a, U8894b, U8894c. Work order: [#8894](https://github.com/saadshahd/roundup/issues/8894). No contract, RPC, App seam command, Token or glossary term; no command's reply changes. Tauri runs a plain `fn` command on the main thread, and an `async fn` or `#[tauri::command(async)]` off it.

**U8894a a command that reads, writes or spawns runs off the main thread.** Given the shell's `#[tauri::command]` functions, when the Project, capture and path commands below are called, then each is `async` (or `#[tauri::command(async)]`) and returns the reply it returned before (test: `u8894a_*` in `apps/desktop/src-tauri/tests/`; the shell's existing command tests stay green):

| Command | Work that left the main thread |
|---|---|
| `feedback_facts` | spawns `sw_vers`. |
| `close_project` | `save_open()` writes the open-Projects file. |
| `recent_projects`, `projects` | read the Project store. |
| `canonical_project_path` | `canonicalize` on a possibly slow or network disk. |

Policy: the sync commands `rename_project`, `fork_colour`, `terminal_output_stop`, `terminal_output_consumed`, `save_pasted_image` and `save_dropped_image` are judged by the same rule: one that does file or process work becomes `async`; one that only reads memory may stay on the allow-list of U8894b with that reason.

**U8894b a source scan names every command left on the main thread.** Given the `.rs` files under `apps/desktop/src-tauri/src/`, when the scan test lists each `#[tauri::command]` function that is neither `async fn` nor `#[tauri::command(async)]`, then it fails for any listed name that is not on a named allow-list in the test, and each allow-list entry carries its reason (test: `u8894b_sync_commands_are_allow_listed`). The allow-list holds only commands that need the main thread or touch memory alone: `native_material`, `set_window_title`, `drag_window`, `zoom_window` and `set_menu_bar` for AppKit window and menu calls, plus any command U8894a's policy keeps with its reason. A new sync command with no entry fails the scan.

**U8894c window and menu calls stay on the main thread.** Given `set_menu_bar`, `drag_window` and the other window or menu commands on U8894b's allow-list, when the change lands, then they remain plain `fn` commands (policy: the diff leaves them unchanged; U8894b's allow-list holds the reason).
