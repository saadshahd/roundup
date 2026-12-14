# The Board surface (SB1 to SB6)

Module: `apps/desktop/src/boards` (the webview). Ids: SB1 to SB6. The Board mounts `@excalidraw/excalidraw` (already bundled for Pads) over the Project centre screen and syncs its scene with the Daemon's `board.read`, `board.edit`, `board.presence` and `board.changed` contract (#10005).

**SB1 ⌘S pulls the Board over the centre, and it persists per Workstream.** Given an open Project with a Workstream selected, pressing `⌘S` from any focus context opens the Board over the centre: its header names the Board, the Workstream and the actors (You and every Agent of the Workstream), and `board.read { home }` loads the Workstream's items into Excalidraw. Pressing `⌘S` again or `Esc` closes it; reopening restores the Board's items from the Daemon. Tests (`sb1_`): `sb1_a_key_pull_opens_the_board_over_the_centre`, `sb1_the_board_persists_between_pulls`.

**SB2 Excalidraw changes send `add`, `move` and `delete` ops.** Adding, moving or deleting an element in Excalidraw diffs against the last synced Board items and sends one `board.edit` with `expectedRevision` and the matching `BoardOp` entries. Tests (`sb2_`): `sb2_excalidraw_changes_send_add_move_and_delete_ops`.

**SB3 Kept locks refuse foreign edits and name the holder.** Locking or unlocking an element sends `lock`/`unlock` ops and names the state in the status line. Elements locked by another Actor mount with `locked: true` in Excalidraw; any attempt to move, unlock or delete them sends no op, names the holder (`Edit refused — kept-locked by <name>`), and resyncs the canvas. Tests (`sb3_`): `sb3_locking_and_unlocking_sends_lock_ops_and_names_status`, `sb3_touching_a_foreign_locked_item_refuses_and_resyncs`.

**SB4 A live pointer gesture defers remote updates until pointer-up.** While the user's pointer is down on the canvas, an incoming `board.changed` refetch does not overwrite the active canvas scene; once the pointer lifts, the latest scene syncs. Tests (`sb4_`): `sb4_a_live_gesture_defers_remote_scene_updates_until_pointer_up`.

**SB5 Presence heartbeats while open; `board.changed` refetches and updates the scene.** While the Board is open, the App sends `board.presence { home, holding, acting }` about every 10 s and sets `acting: "drawing"` on pointer-down; after close no heartbeat is sent. A `board.changed` event refetches `board.read` and updates Excalidraw. Tests (`sb5_`): `sb5_the_heartbeat_runs_while_open_and_stops_when_closed`, `sb5_board_changed_refetches_and_updates_the_scene`.

**SB6 `BoardItem` values round-trip cleanly through Excalidraw elements.** Strokes, arrows and text convert to Excalidraw skeletons and back to `BoardItem` preserving kind, position, geometry and text. Tests (`sb6_`): `sb6_board_items_round_trip_through_excalidraw_elements`.
