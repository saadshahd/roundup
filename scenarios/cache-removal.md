# Hot paths hold no cache; each read is incremental or indexed (DC9841)

Module: `crates/agents` (`src/claude_code/`), `crates/terminal`, `apps/desktop/src` (`changes/`, `todos/`, `rail/`, `terminal/`, `keys/`, `ui/`, `extensions/`). Ids: DC9841a–DC9841j. Work order: [#9841](https://github.com/saadshahd/roundup/issues/9841). Terms: Door, Rail, Terminal (`GLOSSARY.md`). Principles: P10. Rule 7 holds.

A cache hides a slow read or a rebuild. Each row names why the uncached path is slow, removes that cost, and deletes the cache in the same PR; no site keeps a fallback cache and no PR adds one. A `createMemo` may stay only when it is the reactive graph's own node and holds no copy of derived data; the PR says so per site. Behaviour is unchanged. Each implementation PR carries the `docs/perf.md` R25 table (before/after, one host, one session, panel-click and keystroke rows) and a `Reuse:` section (rule 9). The rows split into child Issues, one module directory each, blocked in the order below when one run cannot hold them.

## Checks on main

1. Overview cache: `crates/agents/src/claude_code/overview_cache.rs`, `cached_overview`; readers `crates/agents/src/rail_view.rs` and `crates/agents/src/claude_code/conversation.rs`.
2. Terminal identity probe: `crates/terminal/src/identity.rs`, `ghostty_version`; field `ghostty` of `Shared` in `crates/terminal/src/lib.rs`.
3. Lens memo: `apps/desktop/src/changes/ChangesView.tsx`, `createLensed`.
4. Choices cache: `apps/desktop/src/todos/dependencyGroups.ts`, `choices`.
5. Rail signatures: `apps/desktop/src/rail/railTree.ts`, `signatures`, `shown`.
6. Picture elements: `apps/desktop/src/terminal/pictures.ts`, `pictureElement`.
7. Modal memo: `apps/desktop/src/keys/registry.ts`, `shownModal`.
8. Drop index: `apps/desktop/src/ui/treeDrop.ts`, `isLegalIndex`.
9. Layout cache: `apps/desktop/src/extensions/Statechart.tsx`, `cache`.
10. Perf rows and the R25 table rule: `docs/perf.md`, Perf work and evidence (R25–R27).

## Acceptance

**DC9841a no overview cache.** Given a Door's transcript, when the file watcher reports it changed, then the Door's own row takes the new parse state from the appended bytes alone, and the Rail view and the conversation read that row's field; `cached_overview` and its string-keyed `Arc<Mutex<Entry>>` map are gone (`dc9841a_a_changed_transcript_updates_the_door_row_and_the_rail_reads_it`, `dc9841a_overview_cache_is_deleted` asserting the symbol is absent).

**DC9841b no identity probe map.** Given a Terminal spawn, then `terminal.run` sends no separate probe, carries `TERM_PROGRAM=ghostty` and the marker `(roundup)` in `TERM_PROGRAM_VERSION`, and `Shared` holds no version map; herdr-core's `hello` and `terminal.run` reply name no Ghostty version, so the version is the core's own (`dc9841b_terminal_run_names_ghostty_marked_roundup_with_no_probe`).

**DC9841c no lens memo map.** Given a changed file list, when `files()` changes, then each lens's grouping is derived from the change itself, not looked up in a rebuilt per-lens map (`dc9841c_a_files_change_regroups_without_a_lens_memo_map`).

**DC9841d no choices cache.** Given dependency rows, then a row's choice is read from one indexed store keyed by row, and no WeakMap of nested Maps or pruning effect remains (`dc9841d_a_row_reads_its_choice_from_the_index`).

**DC9841e no serialized signature.** Given a Rail tree, when an item moves, appears or goes, then a version counter bumped by that topology change tells the tree to recompute; a change that leaves topology as it was recomputes nothing, and no `JSON.stringify` of the item tree runs on an `items` update (`dc9841e_a_topology_change_bumps_the_version_and_a_move_in_place_does_not`).

**DC9841f no picture cache.** Given a Terminal with pictures, then a reconcile reuses the element already mounted for a slice by its key in the DOM, no element map or FIFO eviction exists, and the picture extent is kept as the scrollback grows, never scanned from the whole scrollback (`dc9841f_a_reconcile_reuses_the_mounted_picture_element`, `dc9841f_the_extent_grows_with_the_scrollback_without_a_scan`).

**DC9841g no modal memo.** Given open modals, then `modalOutsideTracked` reads the top modal directly, with no memo whose only job is to cache one call (`dc9841g_the_top_modal_is_read_without_a_memo`).

**DC9841h no drop index cache.** Given a drag, when the pointer moves, then the legal index is computed from the pointer and the tree's index without a single-entry cache, in the same result as before (`dc9841h_a_pointer_move_finds_the_legal_index_without_a_cache`).

**DC9841i no layout cache.** Given a statechart, then a chart renders its layout from its definition without a keyed cache (`dc9841i_a_chart_renders_without_a_layout_cache`).

**DC9841j perf holds (policy).** Each implementation PR's R25 table shows the panel-click and keystroke rows no worse than 10% above before, and rule 7's budgets (`just perf`, `just perf-keystroke`) hold; a memo kept under the rule above is named with its reason in the PR body.
