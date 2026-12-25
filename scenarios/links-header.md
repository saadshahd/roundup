# The links strip over an Agent's Terminal (LH1 to LH31, retired in part by LKS1 to LKS6)

Modules: `crates/agents` (`claude_code/`), `crates/contracts`, `crates/rupd`, `packages/contracts/generated/`, `apps/desktop/src` (`links/`). Ids: LKS1 to LKS6 ([#12380](https://github.com/saadshahd/roundup/issues/12380), key `links-strip-matches-approved`, below); LH29 to LH31 ([#9660](https://github.com/saadshahd/roundup/issues/9660)); LH28 (#7968); LH25 to LH27 (#7961); LH15 (#7625); LH1 to LH13 (#7369, #7370). Terms: Agent, Daemon, App, link (`GLOSSARY.md`); a **turn stop** is the end of an Agent's turn (A7180a). Source: the owner, 2026-12-24, #12380: "I would remove all of these and keep only the must read pads links, and the alive server links other than the rest is pure fluff and noise the makes the feature fully unusable". The side call, the link set, the icons, the count, the collapse and the `Links header` setting are retired below; what stands is named per paragraph.

Policy, Must not: no in-app browser or webview; no chat view; no model call for links; nothing opens without the user's click. A new RPC method, event or type follows the Contract recipe of `.agents/builder.md` (rule 4).

**LH1 retired by LKS6.** No gate reads the turn text and no model call runs for links.

**LH2 retired by LKS6.** No call returns a link set, so no json-render spec, catalogue or entry schema exists. `one_shot` keeps its shared rule from LH16.

**LH3 retired by LKS2.** No model answer reaches a link; a server's address is the Agent's own assistant text and only `http` or `https` on a loopback host with a port counts.

**LH4 retired by LKS3.** No link set is stored or sent; the server list and its event are LKS3's.

**LH5 retired by LKS6.** There is no call to propose; a link opens only on the user's click (LKS1).

## The strip's place over the Terminal (LH6 to LH12)

Module: `apps/desktop/src/links/`. Policy, Must not: no in-app browser or webview; no chat view; the strip lists no text the Agent wrote beyond a Pad's name and a Markdown link's text; nothing opens without a click.

**LH6 the strip lies over every centre's Terminal and never moves it.** Given the centre of any Agent (a Door's and a Mode Agent's included), when the strip shows, a link joins or leaves, or it is absent, then it is laid over the Terminal's fixed top inset and the Terminal's width, height and offset are the same before and after each change; the strip takes no layout space, and the Terminal never resizes or redraws because of it. The strip's box and the first row's box do not intersect. Asserted in `lks1_with_nothing_to_show_no_element_renders_and_the_terminal_box_is_equal` (LKS1) and the inset case of `apps/desktop/src/terminal/lh12_overlays.test.tsx`.

**LH7 retired by LKS1.** No Editor or Terminal icon; `⌘T`, New Terminal and the Rail's menu are the other ways in.

**LH8 retired by LKS1.** No icon per entry and no catalogue.

**LH9 retired by LKS5.** No `+N` count; more icons than fit scroll sideways.

**LH10 retired by LKS1.** No collapse and no handle; the strip is the same while the Agent works or idles.

**LH11 the strip holds on `agents-10` at 1512×950 in dark and light, and the keystroke budget stands.** Given the `agents-10` seed, when the strip shows Pads and servers with names, as icons alone and with ended links held (LKS4), then the design critic passes it against the pictures of #12380 and `just perf` shows no keystroke regression above rule 7's 10%. Observer: `just capture` and `just perf`; the critic's pass is the proof, no test.

**LH12 no App control over a Terminal covers a row of its text.** Owner, 2026-11-18, #7527: "nothing interferes". Given a Terminal with output on its first rows, when any App control is drawn over it (the strip, the Resume line of U7211a, the Door state of a stopped Door, the latest-output control, the turn strips, and any other overlay on the Pane), then its box lies within the Terminal's fixed top inset (LH6) or outside the cell grid (the Pane's padding, the scrollbar gutter), and intersects no row of text; the one exception is the stopped Door's state, which covers the last output by design (U143). Where a control needs more room than the inset, it takes the inset's place, never a row below it, and no control resizes the Terminal. This supersedes U7211a's covering of the top row. Asserted in `lh12_no_overlay_on_the_terminal_intersects_a_text_row` in `apps/desktop/src/terminal/lh12_overlays.test.tsx` (each overlay shown in turn over a Terminal; its box against the emulator's row boxes; the Terminal's size unchanged), with the Resume line's U7211a test updated to the inset.

**LH13 retired by LKS5.** No `+N` count, so no second row and no popover.

**LH14 retired by LKS5.** No `+N` reveal.

**LH15 `terminal.open` accepts any Agent as owner.** Found by [#7625](https://github.com/saadshahd/roundup/issues/7625): `terminal.open` (X12) refused every owner but a Workstream. Narrows X12: no new method or type. Given an open Project with a Workstream `w` and a Mode Agent `m` (a node of Kind Agent that is not a Workstream), then `terminal.open {workstream: "m"}` starts the login shell as X12 says, owned by `m`, returns `{terminal_id}`, adds no Rail node, and `terminal.list` shows `owner: "m"`. An unknown id is still `NOT_FOUND`. Removing `m` closes its Terminals as removing a Workstream does (X12). Tests: `lh15_open_accepts_an_agent_as_owner` and `lh15_an_unknown_owner_is_still_not_found` in `crates/agents/tests/scenarios/`. The header's Terminal icon is retired (LH7).

**LH16 retired by LKS6.** No call, so no limit of its own. One rule stays for the stop check: every schema `one_shot` passes to `--json-schema` has no `$schema` key (Claude Code refuses draft 2020-12 with exit 1, #7965), `$defs`, `$ref` and `title` kept. Asserted in `lh16_the_schema_reaches_the_cli_without_its_dollar_schema_key` in `crates/agents/src/claude_code/one_shot.rs`.

**LH17 retired by LKS6.** No `links.log`. The cause of a non-zero exit still carries the CLI's first stderr line (`exit status: 1: <line>`), for every caller of `one_shot`; asserted in `lh17_a_failed_exit_carries_the_first_stderr_line` in the same file. The stop check's log is SN1 to SN4.

**LH18 retired by LKS6.** One rule stays: the Daemon's logs hold no turn text. Nothing is kept per Agent but the named addresses of LKS3.

## What the Agent made for the user (LH19 to LH24)

**LH19 retired by LKS1.** No `agent.made`, `MadeItem` or `MadeKind`; the Pad's creator (`Pad.creator`) stays as a record. Which Pads show is PA15.

**LH20 retired by LKS1.** No `agent.made` event; the Pad's own events and PA2 are enough.

**LH21 retired by LKS1.** No made icon.

**LH22 retired by LKS1.** No made item to click; a Pad opens in the centre from its strip link (LKS1).

**LH23 retired by LKS5.** No six-icon limit.

**LH24 retired by LH11.** LH11 holds the strip's observer.

**LH25 `terminal.open` starts in the Agent's folder.** Owner, 2026-11-26, #7961: "the editor icon should open the worktree not the project in roundup, same as the terminal bubble". The folder of a Rail node `n` of an open Project is, in order: its Worktree record's path; else the top of the linked git worktree that holds `n`'s newest recorded write (the top U7952a's `OwnedGroup.checkout` names, found from the Daemon's records, never from a path the caller sends); else the Project folder. A recorded write whose checkout no longer exists is passed over for the next newest, and with none left the Project folder answers. No `agent.dir` method or `AgentDir` type exists; the folder is internal to the Daemon.
- `terminal.open {workstream: id}` resolves the folder itself and starts the login shell there, with X7's environment; with `workstream: null` it starts in the Project folder as X12 says. The call carries no path. This amends X12's "in the Project folder".
- Asserted in `lh25_the_folder_is_the_worktree_record_else_the_newest_write_checkout_else_the_project` and `lh25_a_missing_checkout_falls_back` in `crates/agents/tests/scenarios/lh25_dir.rs` (fake checkouts), and `lh25_terminal_open_starts_in_the_agents_folder` and `lh25_a_project_owned_terminal_stays_in_the_project` in the same file (the spawned shell's working directory, a fake spawner).

**LH26 `⌘T` and the Rail's New Terminal open the Agent's folder.** Given an Agent selected, when the user presses `⌘T` or uses the Rail's New Terminal on it, then each makes one `terminal.open` owned by that Agent and the shell starts in its folder (LH25); on a Project-owned Terminal nothing changes. No Editor or Terminal icon exists; "Open in editor" is the Rail row menu's. Asserted in `lh25_terminal_open_starts_in_the_agents_folder`.

**LH27 retired by PA15 and LKS1.** The strip shows Pads with an open need and running servers, and nothing else: no Todo, no file, no link kind more. `MadeKind` and `agent.made` are gone (LH19).

**LH28 retired by LKS1.** No file entry; a named file is in the Terminal's own text.

**LH29 retired by LKS1.** No `Links header` setting (U6372f); the call it stopped no longer exists.

**LH30 retired by LKS6.** No call to stop, for everyone.

**LH31 the Rail's PR mark opens its PR.** See U7371d (`scenarios/ui-worktree-status.md`); the chip is the Rail's own and not the strip's. Asserted there.

## The links strip (LKS1 to LKS6)

Owner, 2026-12-24, [#12380](https://github.com/saadshahd/roundup/issues/12380), key `links-strip-matches-approved`: "I would remove all of these and keep only the must read pads links, and the alive server links other than the rest is pure fluff and noise the makes the feature fully unusable"; the owner tried a live draft beside today's App and picked "Yes, file it as drawn (Recommended)". The approved look wins over any older scenario, design Check or taste rule; the draft's patch is the Issue's first comment. Modules: `crates/agents` (`claude_code/`), `crates/contracts`, `crates/rupd`, `packages/contracts/generated/`, `apps/desktop/src` (`links/`). LH1 to LH5, LH7 to LH10, LH13, LH14, LH16 to LH24, LH28 to LH30 are retired above and LH6, LH11, LH15, LH25 to LH27 amended; LH12 and LH31 stand.

Policy, Must not: no model call for links; no count, fold, menu or setting that brings a removed link back (tracker ticket, asked link, named file, made file, PR, Editor, Terminal, `+N`, the collapse arrow, the `Links header` setting); no request to a server; no timer; nothing opens without the user's click. A new RPC method, event or type follows the Contract recipe of `.agents/builder.md` (rule 4), and its names enter `GLOSSARY.md` in the implementation PR in place of the Link set, Links header, Made list and Links header switch rows.

**LKS1 the strip shows only Pads with an open need and running servers; with neither it renders nothing.** Given the selected Agent, when it has Pads whose Home is its Workstream with an open need (`read` or `pick`, PA15) or running servers (LKS2), then the strip over its Terminal holds one link for each, Pads first, newest need first, then servers; a Pad's link leaves when the Daemon clears its need (PA2) and returns when an Agent sets it again; a click or Enter on a Pad opens it in the centre and on a server opens its address in the browser, once. Given neither, then no strip element exists and the Terminal's box and top inset are the same as with links (LH6, LH12 stand). No tracker, asked, file, made, PR, Editor or Terminal link is drawn and no `Links header` setting exists. The strip sits 4px from the top and 8px from the right inside the Terminal's inset (28px from the right beside the read-only mark); its group is named `Links`; a Pad's tooltip is `Read: <name>` or `Pick: <name>`. Asserted in `lks1_the_strip_shows_open_need_pads_then_servers_and_nothing_else`, `lks1_a_cleared_need_leaves_and_a_new_one_returns` and `lks1_with_nothing_to_show_no_element_renders_and_the_terminal_box_is_equal` in `apps/desktop/src/links/lks_strip.test.tsx` (roles, names, call counts of the open actions, the Terminal's measured box in every state). The look (24px links, 4px padding and gaps, `--text-small`, `--grey`, `--text` on hover and focus, the tooltip below and end-aligned) is `policy`, judged by the design critic against the Issue's pictures, dark and light.

**LKS2 a server shows only when the Agent's own reply names its address and that Agent's process listens on the port.** Given an Agent, when its assistant text blocks name an address with the scheme `http` or `https`, on `localhost`, `127.0.0.1` or `[::1]`, with a port, then the Daemon keeps the last address per port, path and query included; tool output and the user's words name none. The server shows only while a process of that same Agent listens on that port now, by the marks the memory guard already reads (a background shell or detached process of the Agent counts, and so does a tunnel it runs on this Mac); a port held by another program or another Agent, and a server on another Machine, show nothing. Its name is the reply's Markdown link text, else `:<port>`; its tooltip is its address, or `<name>: <address>` when only icons show. Asserted in `lks2_a_local_address_with_a_port_is_named_and_the_last_per_port_wins`, `lks2_an_address_without_a_port_or_off_this_mac_is_not_named`, `lks2_only_assistant_text_blocks_are_read_and_the_offset_moves_on` and `lks2_a_listening_port_names_only_the_pids_asked_about` in `crates/agents/src/claude_code/servers.rs` (fake transcripts, processes and sockets).

**LKS3 a server that stops leaves without a new turn, and returns when it listens again.** Given a running server's link, when its process exits, then the link leaves within about 1 s; when a process closes its port and lives on, it leaves at the guard's next read, 30 s at most; when a process of the Agent listens on that port again, the link returns at the guard's next read, about 1 s, with no new reply. The Daemon reads ports only on the guard's existing wakes and emits an event only when an Agent's list changes. Named addresses survive a Daemon restart, and the transcript is read only after its stored offset, so a restart names nothing twice and misses nothing. Asserted in `lks3_a_restart_keeps_the_named_addresses_and_reads_only_after_the_stored_offset` and `lks6_a_stopped_listener_leaves_the_next_read` in `crates/agents/src/claude_code/servers.rs`, and a real listener bound, named in a reply, stopped, seen to leave, bound again and seen to return, in the Daemon's tests.

**LKS4 while the pointer or keyboard focus is on the strip no link moves.** Given the strip with links, when the pointer is over it or keyboard focus is within it, then no link changes position: a link that ended stays in place, struck through at half opacity, disabled and doing nothing, with the tooltip `Server stopped` or `Nothing left to do here`; a new link joins at the left. When both the pointer and focus have left, the ended links leave. Asserted in `lks4_an_ended_link_stays_disabled_while_the_pointer_is_on_the_strip`, `lks4_an_ended_link_stays_while_focus_is_within_and_leaves_when_both_go` and `lks4_a_new_link_joins_at_the_left_without_moving_the_others` in `apps/desktop/src/links/lks_strip.test.tsx` (roles, disabled state, call counts of a click on an ended link: none).

**LKS5 names show for every link or for none, by the room there is; each link keeps its full accessible name.** Given the strip, when links × 80px fit in at most half the Terminal pane less 32px (clear of the centred latest-output button), then every link shows its icon and name (at most 24ch); otherwise every link is its icon alone, never a name cut to a letter; when more icons fit than the width allows, the row scrolls sideways. Each link's accessible name is its full name in both modes. A click or Enter on a Pad opens it in the centre and on a server opens its address in the browser, once (LKS1); a server's name is its reply's Markdown link text, else `:<port>` (LKS2). Asserted in `lks5_names_show_for_every_link_or_for_none` and `lks5_every_link_keeps_its_full_accessible_name` in `apps/desktop/src/links/lks_strip.test.tsx` (the strip's width set across the threshold; roles and names).

**LKS6 no model call runs for links, and an Agent that named no address causes no port read.** Given any Agent turn, when it stops, then no model call, gate or retry for links runs and no `links.log` is written; the stop check's calls, answers and `stop-check.log` are unchanged (SN1 to SN4 hold for it), and the Daemon's log holds no turn text (LH18). Given an Agent whose replies named no address, when the guard wakes, then no socket or process is read for links; where Agents did name addresses, only their own processes are read. No request goes to any server. Asserted in `lks6_a_server_shows_only_while_its_named_port_is_listening_and_agents_naming_nothing_are_not_read` in `crates/agents/src/claude_code/servers.rs` (a fake model and a fake process reader that count their calls), and `just perf` holds with roundup under 1% CPU with ten idle Agents (`docs/perf.md`).

Regression Checks on main:

1. `scenarios/links-header.md`, LH12 and LH31: no overlay covers a row of Terminal text, and the Rail's PR mark opens its PR.
2. `scenarios/pads.md`, PA2: the Daemon clears a Pad's need.
3. `scenarios/side-call-logs.md`, SN1 to SN4: the stop check's log stands.
