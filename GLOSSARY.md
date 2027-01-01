# roundup

roundup supervises coding Agents in each open Project from a macOS App. Each row names one term: the Code term identifiers, types and RPC methods use (with its code spellings), the User label the App's own words use (`same` = the term itself, `none` = code only) and the Avoid words that no public name may contain outside `crates/agents/src/claude_code/` (`AGENTS.md` rule 6; `—` = none). Definitions live in the scenario that introduces each term; `docs/adr/` holds decisions.

### Code terms and user labels

| Code term | User label | Avoid |
|---|---|---|
| Wall clock (`provenance::now_ms`) | none | — |
| Quota headroom (`QuotaHeadroom`, an Adapter's normalized remaining share, reset time and cost-tier weight; internal, P14) | none | — |
| Auto route (`auto_route`, the pure selector of an `auto` launch's Engine, Model and Effort) | none | — |
| Route reason (`route_reason`, the one-line why of an `auto` pick) | none | — |
| Simulated world (`sim::World`, `crates/sim-page`, `crates/sim-shim`, `SIM_SHM`: real programs whose clock, waits, random bytes and faults the test drives) | none | — |
| Story (`sim::stage::Stage`: what a simulator test plays in the Simulated world; it starts programs, speaks to them and hears of faults; `sim::flow::Scenario` names each, and a `sim::fate::Harm` is what befalls the Daemon in it) | none | — |
| Order ledger (`sim::ledger::Ledger`, `sim::judge`: each order a Story gave, what roundup answered and which Agent read it, and the finding on each at the end) | none | — |
| Effect (`sim_page::Class`, `EffectRecord`: a numbered act of a program on the world's disk, sockets or processes) | none | — |
| Handler (`rpc::Handler`, the typed function `dispatch_methods!` calls) | none | — |
| With params (`rpc::WithParams`, marks a Handler that takes the decoded params) | none | — |
| Context only (`rpc::CtxOnly`, marks a Handler of a method with no params) | none | — |
| Busy counters (`daemon.busy`, `daemon_busy`, `rpc::busy`, `BusyRow`, `BusyKind`, `rup busy`: each method's, each periodic pass's and each child process kind's (`BusyKind::Spawn`) calls and wall ms since the Daemon started) | none | — |
| Hot sample (`hot::Heat`, `hot::tick`: the stack sample file a Daemon writes when its CPU stays above 30% for 60 s, `hot-sample-<unix s>.txt` in the Project data folder) | none | — |
| Declared result (`rpc::Declared`, a type a Handler may return for a declared result, so the wire bytes stay as the answerer sent them) | none | — |
| Code term | same | — |
| User label | same | — |
| App copy catalogue (`copy`) | same | — |
| Start Door | Start | — |
| Retry Door | Retry | — |
| Phone access (`Phone`, `Daemon::set_phone_access`, `start_phone`, `phone_address`, the phone server's switch, port and session list) | Answer from your phone | — |
| Phone authority (`Authority`, the certificate authority made once on this Mac; `phone_fingerprint`, `open_phone_download`) | Certificate | — |
| Sign-in code (`Access::issue_code`, `phone_sign_in_code`: one-time, 2 minutes, traded for a session cookie) | Sign in | — |
| Signed-in phone (`SignedIn`, `signed_in_phones`, `sign_out_phone`) | Sign out | — |
| Phone hub (`Hub`, `Link`: what is encoded, sent and subscribed only while a phone is connected) | none | — |
| No phone access flag (`Flags`, `phone.setHidden`, `phone.hidden`: a node and every node under it hidden from phones) | No phone access | — |
| Phone look (`PhoneLook`, `phone.looking`, `phone.disconnect`: a phone that has an Agent's Terminal open, and ending its view) | Open on <phone>, Disconnect phone | — |

### Project and its nodes

| Code term | User label | Avoid |
|---|---|---|
| Project | same | — |
| Extra directories (`extraDirs`, `agent.spawn`, `rup agent spawn --dir`: folders a parent names at spawn, each a vendor `--add-dir`) | Extra folders | — |
| Project start (`StartParams`, `StartKind`, `StartedRow`, `project.start`, `StartFailed`) | same | — |
| Cross-Project Todo call (`TodoUpdateParams`, `TodoAssignParams`, `project.todoUpdate`, `project.todoAssign`: a Todo of another open Project changed through the App, starting no Agent there) | same | — |
| Project map (`project.map`, `ProjectMap`, `MapFile`, `MapDirectory`: the Project's tracked files with their lines, and what each directory says about itself, read on each call) | Map | — |
| File kind (`FileKind`: the kind of a file read from its path alone: Code, Tests, Docs, Build and config, Styling, Data, Scripts, Media, Vendored, Generated or Other; the Map's Kinds switch groups by it) | Kinds | — |
| Opened Project (`Opened`, `project.open`, `openRequested`) | same | — |
| Project opening (`createProjectOpening`, `ProjectOpening`, `ProjectRequest`, `Confirmation`) | Open Project | — |
| App registration (`registration`, `action.closed`) | none | — |
| Project name base (`base`, `ProjectsState.base`) | same | — |
| Project data | same | — |
| Fork (`data.fork`, `ForkColour`, `ForkRefused`: a Project the Fork left out, with its refusal, `fork.json`) | same | — |
| Channel identity (`contracts::identity`: `ChannelIdentity`, `CHANNELS`, `TakenFork`, the one comparison `same_name` and the refusal text of `data.fork`) | none | — |
| Channel (`Channel`: `Stable`, `Dev`, `Source`; the build an identifier names) | Stable, Dev | — |
| Engine (`engine`, `ModelList.engines`) | same | One Engine offer (`EngineOffer`) carries the Engine's own Models and Efforts; a Role or node names the Engine its starts use, `None` keeping the current Adapter. |
| Engine order (`engines.setOrder`, `SetEngineOrder`, `models::default_order`, `models::ordered`: the one order of the Engines the Daemon keeps for the Mac, which Automatic walks to pick the first Engine that is on and has limit left; `opencode` is always last) | Your order | — |
| Permission mode (`PermissionMode`, `permissionMode` on launch calls) | same | — |
| Agent name (`agent_name`) | same | — |
| Agent | same | bot, worker; and session for an Agent. |
| Terminal | same | process, console |
| Terminal preparation (`TerminalPreparation`, `prepareTerminal`, `prepare`, `bind`) | none | — |
| Terminal labels (`terminal::reconcile::labels`, `Listed`, `Step`, `plan`, `reconcile`, `for_agent`, `Terminals::spawn_labelled`: the Project, Agent and Attempt a Terminal in the core carries, and the steps that make the core's live list match the Agents) | none | — |
| Terminal dimensions (`cols`, `rows`, `terminal::window`) | same | — |
| Keystroke sample (`KeystrokeSample`) | keystroke sample | — |
| Keystroke measurement (`MeasureParams`, `Measurement`, `terminal.measure`) | keystroke measurement | — |
| Original Terminal program (`TerminalInfo.program_pid`, `Terminals::program_pid`) | none | — |
| Terminal incarnation (`TerminalInfo.incarnation`) | same | — |
| Shell mark | same | shell integration (as a name; it is the means) |
| Printed command (`PrintedCommands`, `agent.printedCommands`, `agent.runPrinted`, `Terminals::claim_free_shell`: a line of a `sh`, `bash`, `zsh` or `shell` block an Agent printed, read from its conversation record; a click runs one in a shell the Agent owns whose prompt is free) | command | — |
| Turn | command | — |
| FloatingLine (`ink/FloatingLine.tsx`) | none | — |
| Terminal owner (`terminal::TerminalOwner`, `Terminals::serve_owner`, `Terminals::attach_owner`, `Terminals::with_terminal_owner`, `Terminals::terminal_owners`) | same | — |
| Update exit (`exit_for_update`, `updater`, `Offered`) | Update available | — |
| Updates (`updates`, `install_update`, `earlier_versions`, `install_earlier_version`, `update_core`, `check_updates`, `look_for_updates`, event `updates-changed`, `Updates`, `core_update`, `roundup:updates-told`: the versions of roundup and herdr-core and which are ready) | Updates | — |
| Cached rows (`Connection::with_cached_rows`) | same | — |
| Bubble | same | overlay, popup |
| Bubble focus (`closeFocused`) | none | — |
| Pull | same | summon, fling |
| Run | same | — |
| Show request (`terminal.show`, event `terminal.shown`) | same | — |
| Terminal catch-up (`CatchUpParams`, `CatchUp`, `terminal.catchUp`, `Terminals::catch_up`) | same | — |
| Snapshot | same | — |
| Workstream | same | room, folder |
| Clear done (`workstream.clear_finished`, the Rail icon and card that clear a Workstream's finished and opened Agents) | Clear done | — |
| Workstream state (`WorkstreamState`, `RailNode.workstream_state`; apart from the Door's own Status Kind) | same | — |
| Group (`NodeKind::Group`, `GroupNode` and its `short_names` and `full_name`, `GroupParams`, `SpawnGroup`, `rail.group`, `Rail::group`) | same | — |
| Mode (`agent.createMode`, `agent.setModePrompt`, `agent.restartMode`, `RailNode.mode_prompt`, `CreateModeParams`, `ModePromptParams`, `ModeRestartParams`, `SpawnRole::Mode`: the `agent.spawn` role that starts a Mode beneath a root Agent; `Role::Extension`, `NodeKind::Extension`, `ExtensionNode`, `ExtensionState`: an Extension's Mode, EP12) | same | — |
| Pick up (`agent.pickUp`, `agent_pick_up`, `PickUpParams`, `Daemon::pick_up`, `Agents::start_pickup`) | Pick up | — |
| Call it a day (`agent.callItADay`, `agent_call_it_a_day`, `CallItADayParams`, `Daemon::call_it_a_day`) | Call it a day | — |
| Pickup note (the Pad `note-<Agent id>`) | — | — |
| Handoff (`agent.handoff`, `agent_handoff`, `HandoffParams`, `/handoff`, `Daemon::handoff`, `Agents::start_handoff`, `Agents::end_caller`) | Hand off | — |
| Make a Workstream (`agent.makeWorkstream`, `Agents::make_workstream`) | Make a Workstream | — |
| Save as Mode (`agent.saveAsMode`, `SaveAsModeParams`, `Agents::save_as_mode`) | Save as Mode… | — |
| Auto (`auto`, `AutoParams`, `workstream.setAuto`) | same | — |
| Start choice | same | — |
| Start settings (`SpawnParams.settings`, `start_settings`, `LaunchFacts.start_settings`, `Launcher::save_start_settings`, `Launcher::load_start_settings`: the Claude Code settings a starter sends with `agent.spawn`, kept with the Agent) | none | — |
| Queue | same | — |
| Home | same | — |
| Contract methods (`daemon.methods`) | same | — |
| Method description (`api.list`, `api.describe`) | same | — |
| Contract declaration (`declarations`, `Method`, `METHODS`, `owner_namespace`, `Metadata`, `metadata`, `McpChoice`, `PerfDisposition`) | same | — |
| Contract export (`export::generate`, `export::types`, `event_data_declaration`) | same | — |
| Contract fingerprint | same | — |
| Door | none | meta-agent, parent agent, lead |
| Subagent | same | child agent, sub-agent, meta-agent, parent agent |
| Job (`SpawnRole::Job`, wire `job`, `SpawnParams.role`, `Rail::role`) | same | — |
| Consult (`SpawnRole::Consult`, wire `consult`) | same | — |
| Open Job (`OpenJob`, `Agents::open_jobs`) | none | — |
| Job stop (`JobStop`, `Agents::idle_stop`) | none | — |
| Stalled | stalled | — |
| Settled note | none | — |
| Expired (`PadDeletion::Expired`, deletion cause `expired`, `Pads::expire`, `Pads::start_expiry`) | none | — |
| Digest | same | — |
| Wake request (`agent.wake`, `WakeParams.within`, `Wake.due_at`: due in 60 minutes unless `within` names 1 to 1440 minutes) | same | — |
| Wait (`Wait`, `WaitKind`, `DoorFacts.waits`, `agent.wait_end`: one thing an Agent waits for — a wake, an ask, a shell, background Agents or a Todo blocker) | wait | — |
| GitHub tool (`github.prGet`, `github.issueGet`, `github.prSetBody`, `github.prReady`, `github.prAutoMerge`, `github.prCreate`, `github.branchRules`; the Door's tools `github_pr_get`, `github_issue_get`, `github_pr_set_body`, `github_pr_ready`, `github_pr_auto_merge`) | same | — |
| History read (`history.read`, `HistoryReadParams`, `HistoryRead`, `HistoryAsk`, `HistoryMark`, `HistoryMarkKind`, `HistoryEngineCount`, the capability `history`: a Project's past asks from Claude Code, newest first, with their marks and the count of sessions by engine; no message text leaves the Daemon) | same | — |
| Model choice (`models.choose`, `ChooseParams`, `ChooseItem`, `Choose`, `ChooseAnswer`, `ChooseStatus`: a small model of the user's own Claude Code or agy picks one of the given choices for each of up to 20 items, or none; one call at a time, no tool allowed) | same | — |
| Quiet Digest (`is_quiet_digest`) | same | — |
| Block | same | — |
| Rollup | same | — |
| Attempt | same | — |
| Status revision | same | — |
| Ordinal (`Ordinal`; an Attempt or Status revision on the wire: a canonical positive decimal string) | same | — |
| Finish count (`Status.finished`, `finished`) | same | — |
| End cause (`EndedBy`, `RunEnd`, `StatusEvent.end`, `ended_by`: why a run ended: `user_stop`, `agent_exit`, `guard`, `host_died`, `app_quit`, `daemon_restart`, `asleep`) | same | — |
| Asleep (`EndedBy::Asleep`, `RailNode::asleep`, `kept_terminal`: the Daemon ended a quiet Agent's program and kept its conversation and last output; the Agent has not finished) | Asleep | — |
| Unseen (`unseen`, `UnseenState`) | Unread result | — |
| Resume (`ResumeParams`, `ResumeMode`) | same; `Wake` for an asleep Agent | — |
| Conversation fact (`RailNode.has_conversation`) | same | — |
| Turn resume (`ResumeWait`, `RailNode.resume`) | `resumes 14:05` | — |
| YOLO (`yolo`, `Permission::Bypass`) | same | — |
| Launch facts (`LaunchFacts`, `Permission`; `Request` to the Launcher; `Launch`, `Origin`, `Attach` to a start) | none | — |
| Conversation overview (`ConversationOverview`, `RailNode.overview`) | same | — |
| Conversion offer (`RailNode.can_make_workstream`, `RailNode.can_save_as_mode`) | same | — |
| Act offers (`RailNode.can_call_it_a_day`, `RailNode.can_pick_up`, `RailNode.can_switch_permissions` (`agent.resume` would find a conversation): the Daemon's answer to whether Call it a day would ask this Agent, or Pick up would start it) | same | — |
| Import (`project.importDiscover`, `project.importCommit`, `ImportPeriod`, `ImportCandidate`, `ImportSelection`, `ImportResult`) | same | — |
| Vendor listing sidecar (`import.list`, `ImportList`, `ImportListed`, `ImportLive`) | same | — |
| Conversation card (`ConversationCard`, `ConversationOverview.card`) | same | — |
| Worktree (a new one lives at `<data>/worktrees/<project name>-<short hash>/agent-<id>`, outside the Project folder; one made before WL8772 stays in `<Project folder>/.roundup/worktrees/`) | Agent folder (shown only as the Agent's own place; never named by its git term) | — |
| Adopted Worktree (`agent.adopt`, `agent.adoptable`, `Worktree.adopted`) | same | — |
| Spawn Worktree (`SpawnParams.worktree {branch, base?}`) | same | — |
| Spawn folder (`SpawnParams.cwd`, optional for an Agent: omitted, the child starts in the caller's own folder; the user and Extensions send it) | same | — |
| Worktree location (`worktree::WorktreeLocation {machine, repo}`, `Rail::worktree_location`, `worktree::Git::at`: the repository a Worktree was made from and its Machine, absent for the Project's own folder; not on the wire) | none | — |
| Prepared directory | same | — |
| Spare Worktree (a roundup Worktree on no Agent's branch, kept in the data folder beside the Agent folders and made ready by the Project's `spare.json` `prepare`; `agent.spawn {worktree: {branch}}` takes one) | same | — |
| Clear refusal `dirty_worktree` (`ClearRefusal`: a Door-stopped child whose Worktree holds an uncommitted change and no adopter) | none (the Door names it to the user in its summary) | — |
| Clear refusal `worktree_unchecked` (`ClearRefusal`: a stopped or finished child whose Worktree's Git check failed, so nothing was removed for it) | none (the Door names it to the user in its summary) | — |
| Clear refusal `waiting` (`ClearRefusal`: a child with an open Wake request or an unanswered question to another Agent) | none (the Door names it to the user in its summary) | — |
| Worktree state | none (the Rail's change count shows it; the App names no state of a folder) | — |
| Saved work (`refs/roundup/saved/<agent id>`: the commits the Base lacks and one commit of the staged, unstaged and untracked-not-ignored files, kept when an Agent's Worktree is deleted; `rail.restore` and `agent.resume` bring it back) | none | — |
| Disk floor (20 GB free on the volume holding the Project's Agent folders, below which ended Agents' Worktrees are saved and deleted, least recently active first) | none | — |
| Changed file (`ChangedFile`, `ChangedFile.counts`, `ChangedFile.blob`, `LineCounts`) | same | — |
| Owned changes (`agent.ownedChanges`, `OwnedGroup.checkout`) | same | — |
| Workstream changes (`ChangeWrite`, `Rail::note_change`, `Rail::changes_keeper`, `workstream_changes`: the files an Agent under a Workstream wrote, each with its before and pending blobs, filled by each Engine's before event and git rewrites) | none | — |
| Owned group key (`OwnedGroupKey`, the `group` of `agent.compareFile`) | same | — |
| Item note (`ItemNote`, `Item`, `ItemTarget`; the Message entry's `Group:` key names the item) | Note on module, flow or file | — |
| Spot (`Spot`, `SpotSource`, `SpotPlace`, `Spots`, `ScanSpots`, `SpotInput`, `agent.spots`, `agent.postSpots`, `agent.repeatScan`: lines of a file a source points at, a repeat or a tool's mark; never "Mark", which is a report mark) | Repeats, or the tool's name, on a line | — |
| Moved code (`Moved`, the Changes view's moved and renamed lines; never "Mark", which is a report mark) | Moved from, Renamed | — |
| Compare target (`CompareTarget`, the `to` of `agent.changedFiles` and `agent.compareFile`) | same | — |
| File comparison (`agent.compareFile`, `CompareFileParams`, `FileComparison`, `FileContent`) | same | — |
| Remote main (`agent.remoteMain`, `RemoteMain`) | Remote main | — |
| Fetch (`agent.fetchRemoteMain`, `FetchedMain`) | Fetch | — |
| Base | same | — |
| Resource use | same | — |
| Landing | same | — |
| Discard | same | — |

### The App

| Code term | User label | Avoid |
|---|---|---|
| App | same | — |
| App seam | same | — |
| App Settings | same | — |
| File drop | same | — |
| Feedback report (`feedback.send`, `feedback.check`) | Send feedback… | — |
| Feedback draft (`feedback::draft`, `feedback.draft`, `feedback.drafts`, `feedback.draftGet`, `feedback.draftDiscard`, `feedback.draftDrop`, `feedback.draftRestore`, `feedback.draftMerge`, `feedback.failed`, `feedback.drafted`, `RailNode.feedback_drafts`: a report about a roundup failure, one per kind of failure in a Project, kept until the user sends or drops it) | Report | — |
| Automatic reports (`ReportingSettings`, `daemon.getReporting`, `daemon.setReporting`: whether Agents draft Feedback drafts on their own; off until the user turns it on) | Automatic reports | — |
| Window bar | same | — |
| Project tab | same | — |
| Tab mark | same | — |
| Rail (`Rail::name`, `Rail::last_id`, `Agents::rail_name`, `Agents::rail_last_id`, `rail.tree`) | same | — |
| Rail deletion redo (`RedoParams`, `rail.redo`, `Deletion.restoration`, `Agents::redo_reversible_with`, `Agents::acknowledge_restoration_in`, `Todos::redo_workstream_in`, `Pads::redo_workstream_in`) | Redo | — |
| Rail selection removal (`RemoveSelectionParams`, `rail.removeSelection`, `Removal.selection`, `Todos::retain_workstream_in`) | Remove | — |
| Rail move (`agent::MoveToProjectParams`, `agent::RailMove`, `agent::MovedNode`, `agent::MovedConversation`, `agent::MovedId`, `agent::MovedTodo`, `agent::MovedTodoId`, `agent::MovedPadName`, `agent::Stays`, `agent::RailMoved`, `Todos::import_moved`, `Pads::import_moved`, `Pads::discard_moved`, `rail.moveToProject`, `rail.moveFromProject`, `Agents::move_to_project`, `Agents::move_from_project`: a Rail item and its children read from one Project's Daemon and brought into another's) | same | — |
| Rail removal operation (`agent::RemoveParams`, `agent::Deletion`, `agent::DeletionParams`, `Removal.deletion`, `rail.remove`, `rail.deletion`, `rail.restore`, `Agents::rail_deletion`, `Agents::remove_reversible_with`, `Agents::restore_reversible_with`, `Agents::restore_reversible_in`) | same | — |
| Pending change (`PendingChange`, `pendingOf`, `keepAsked`; the Rail's layer of them: `Pending`, `shownOver`, `hide`, `draw`, `launch`) | none | — (Drawing is the Pad sketch term; Rail state never names one) |
| Rail strip (`RailStrip`, `Widths.collapsed`, `STRIP_WIDTH`, `--rail-strip-width`) | Collapse the Rail, Expand the Rail | — |
| Remove this (`agent::RemoveScope::This`) | Remove this | — |
| Remove all (`agent::RemoveScope::All`) | Remove all | — |
| Hint line | same | — |
| Shelf | Bench | — |
| Peek (`ShelfFrame.peek`, `ShelfFrame.unpeek`, `ShelfFrame.peeking`, `ShelfFrame.promote`, `createEdgePeek`, `createRailPeek`) | none | — |
| Scrim | same | — |
| Resize edge | same | — |
| Inbox | same | — |
| Drawer | same | — |
| Switcher | same | — |
| Search (`search.find`, `search.removedAgent`, `FindParams`, `Found`, `SearchHit`, `SearchKind`, `RemovedAgent`, `said`, `removed`, `loose`) | Search | — |
| Removed Agent (`SearchHit.removed`: an Agent off the Rail for good, found by its asks and only read) | Removed | — |
| Ended Workstream (its Door's run ended: `ended_by` is set) | Ended | — |
| Help | same | — |
| Todo | same | task, ticket |
| Reopen (`todo.reopen`, `todo_reopen`) | same | — |
| Owner (`owner`, Todos only; Pads use Home) | same | assignee |
| Priority (`Priority`, `priority`) | Priority | — |
| Handling (`Handling`, `handling`: `unattended`, `prototype`, `sandbox`, `user`) | none | — |
| Updated at (`updated_at`) | a Todo's last-change time | — |
| PR link (`Todo.pr`, `Todo.pr_closes`: `false` leaves the Todo open when the PR merges) | Pull request | — |
| PR check (`PrCheck`, `todo.checkPr`, `todo.checkPrs`, `todo.prChecked`) | same | — |
| Metric (`Todo.metric`) | Metric | — |
| Kill date (`Todo.kill_on`, `Kill`) | Kill date | — |
| Delegate Board | same | — |
| Busy until | "free now", "busy until <HH:MM>" | — |
| Comment (`todo.comment`, `todo_comment`) | same | — |
| Ref (`todo.addRef`, `todo.removeRef`, `todo.refs`, `refs`) | same | — |
| Sketch | same | — |
| Drawing | same | — |
| Pick block (the fenced `pick` block of a Pad or Todo body: 2 to 6 options the user picks from, PK1) | pick | — |
| Toy block (the fenced `toy` block of a Pad or Todo body: one setting drawn as controls with a live consequence, TY1) | toy | — |
| Pad visibility (`Pad.visibility`, `pad.setVisibility`, `pad_setVisibility`, `SetVisibilityParams` in `contracts::pad`; the value is a `RailVisibility`) | shown, internal | — |
| Pad need (`PadNeed`, `PadNeedKind`, `Pad.need`, `PadRow.need`, `pad.need`, `pad_need`, `NeedParams`; what an Agent wants of the user on a Pad: `pick` or `read`, with a `why`) | none ("Ask" is the Ask bar's) | `For you` is its user label |
| Pad pick (`PadPick`, `Pad.picks`, `pad.pick`, `PadPickParams`, `PadPicked`, `PadPickDelivery`; the user's recorded choice of one option of a pick block, kept per Pad and block, PK14) | picked | — |
| Archived Pad (`ArchivedPad`, `pad.archived`, `archived`; a deleted Pad the Daemon still retains: deleted, cleared or expired, not restored) | archived | — |
| Pad kept (`Pad.kept`, `PadRow.kept`, `pad.keep`, `pad_keep`, `KeepParams`; a Pad no automatic clear removes) | none | `Keep` / `Kept` |
| Pad spine (`pad-spine`, `padCentre.shut`, `shutDown`, `createPull` in `ui/pull.ts`; the narrow named edge of the Pad that shuts, opens and drags it, PA8b) | handle, grip | — |
| Pad source (`PadSource`, `source`) | same | — |
| Pad incarnation (`incarnation`, `expectedIncarnation`, `expected_incarnation`) | same | — |
| Pad rename (`pad.rename`, `RenameParams`, `new_name`, `newName`, `PadRenamed`, `previous_name`) | same | — |
| Retained text (`pad_rounds`, `Store::at_revision`, `revision` on `pad.read`, `writtenBy`, `current` on `Pad`; P18) | round, retained text | — |
| Pad source state (`PadSourceState`, `source_state`) | same | — |
| List row (`PadRow`, `TodoRow` in `contracts::pad`, `contracts::todo`: a Pad or Todo without its `text` or `body`, what `pad.list` and `todo.list` answer) | none | — |
| Pad deletion (`PadDeletion`) | same | — |
| Pad (`ExportParams.text`, `ExportParams.images`, `ExportImage`) | same | scratchpad |
| Shortcut file (`ShortcutFileExport`, `shortcuts.export`) | Save to file… | — |
| Editor | same | — |
| Clipboard write (`writeClipboardText`) | same | — |
| Pasted image (`savePastedImage`, `saveDroppedImage`) | same | upload, temp image |
| Paste placeholder | same | — |
| Quote | same | — |
| setWindowTitle | none | — |
| dragWindow | none | — |
| zoomWindow | none | — |
| windowOperations | none | — |
| windowTitleHandler | none | — |
| window-bar | none | — |

### Status

| Code term | User label | Avoid |
|---|---|---|
| Status | same | — |
| Kind | same | — |
| Glyph | same | — |
| Ink | same | — |
| Chip | same | — |
| Live line | same | — |
| Program status (`ProgramStatus`, `terminal.status`) | status | — |
| Call path (`CallPaths`, `agent.callPaths`) | Flow | — |
| Language server | — | — |
| Mark done (`markDone`) | — | — |
| Settle (`settled`, `rail.setSettled`) | Settle, Bring back | — |
| Snooze (`later_until`) | Snooze | — |
| Waiting record (`WaitingRecord`; its `stop` field says a stop, else an ask or permission) | why waiting | — |
| Weight (`Weight`: `quick`, `deep`) | Quick, Deep | — |
| Set-aside item (`set-aside`, `Hand`) | — | — |
| Doorbell (`Doorbell`, `.doorbell`) | — | — |

**Doorbell.** The named pipe in a Daemon's Spool queue that a hook writes one byte to after queueing a report, so the Daemon drains without a file watch (`scenarios/hook-never-waits.md`, A8473q). It carries no data: the item is the report.

**Set-aside item.** A Spool item that was in hand when two Daemons died, moved with its bytes unchanged to the queue's `set-aside` folder (`scenarios/spool-in-hand.md`). The Daemon logs it and puts a `needs-you` note on its Agent's row; no pass reads it as owed or deletes it, and the owner may replay the file by hand.

**Settle.** The user puts a Rail row away until it works, asks or fails (`settled`, `rail.setSettled`, `scenarios/rail-put-away.md`); on a row that cannot be put away it only clears the ask and the error. Not `WorkstreamState`'s value `settled`, which says a Workstream's work is finished.

**Snooze.** The user moves a Rail row to Later until a time (`later_until`); only the time or `Bring back` returns it.

**Mark done.** The words for clearing a `needs-you` on the Phone page and for unsent Messages; in the App the act is Settle (`scenarios/mark-done.md`): keyed by Agent id, Attempt and Status revision, so the Agent's next `needs-you` shows again. It sends nothing to the Agent.

**Program status.** What a program in a Terminal reports about itself with OSC 7501 (`scenarios/terminal-program-status.md`): records of a state, a message and a title that the Daemon folds into the Terminal's Status. `blocked` in a report is Kind `needs-you`; Kind `blocked` stays the Daemon's.

**Waiting record.** What roundup stores per `needs-you` Status of an Agent: the ask, what the Agent was doing, the answer keys and the Weight (`scenarios/why-waiting-record.md`). **Weight** is `quick` for a native permission request and `deep` otherwise, unless the Agent declares it.

**Call path.** The changed functions of an Agent's Worktree and the calls each one added, removed or changed against the remote's main, resolved to real symbols by the project's language server and never by name (`scenarios/call-paths.md`). Its user label is Flow.

**Language server.** The project's own LSP server for one language, started per trace and gone when it ends (`tsc --lsp -stdio` for TypeScript 7 or later); a language with none reads as no server.

**Glyph.** The one ring-fill mark a row shows for its most urgent Kind: `⊗ ◉ ⊖ ◔ ○ ✓`.

### Agents at work

| Code term | User label | Avoid |
|---|---|---|
| Adapter | same | — |
| OpenCode Adapter (`opencode::OpenCode`, `opencode::launch`, `models::Adapter::OpenCode`: the vendor's own TUI run as a black-box PTY; the Engine `opencode`, its Kind from its Terminal's program status, its Models from `opencode models`, no Effort, no resume) | OpenCode | — |
| agy Adapter (`agy::starting`, `agy::launch`, `models::Adapter::Agy`: the Antigravity CLI run as a black-box PTY; the Engine `agy`, its Kind from its hooks, its Models from `agy models`, no Effort, resume by `--conversation`) | Antigravity | — |
| Codex Adapter (`codex::launch`, `models::Adapter::Codex`: the vendor's own TUI run as a black-box PTY; the Engine `codex`, its Kind from its Terminal's program status through the shared `program_fold`, a built-in Model list, Effort from `model_reasoning_effort`, no resume) | Codex | — |
| Signal | same | notification |
| Report id (`report`, `<agent>:<seq>`, `seq::next`) | same | — |
| Outbox (`CiReport`, `CiKind`, `CiKind::TerminalGap`, `CiKind::Commands`, `ci::Outbox`) | same | — |
| GitHub channel (`github_channel::Channel`: rupd's read of the CI reports a run pushed to `refs/roundup/runs/`, through the user's `gh` with ETags and by git, handed to the apply function in `seq` order) | none | — |
| GitHub fold (`github_fold::GithubFold`, `Folded`: a kept Worktree branch's open PR, CI and required-check evidence, asked through the user's `gh api` with ETags only once kept, after a push or an Agent's `gh` command, and every 60 s while a check runs or auto-merge is armed; each answer carries `read_at`) | none | — |
| GitHub send (`github_send::Sender`: rupd's saved-then-sent starts and stops of a CI run, a start pushing `refs/roundup/inbox/<run key>` then dispatching `roundup-ci.yml`, a stop pushing `refs/roundup/stop/<hold>` then cancelling the run) | none | — |
| Mark (`report_marks`, `read_mark`, `write_mark`) | same | — |
| Steer (`PromptError`) | same | inject, nudge |
| First Steer completion (`FirstSteerCompletion`, `Agents::first_steer_completion`) | same | — |
| Interrupt | same | cancel, abort |
| Toast | same | — |
| Held alert (`createHeld`, `ConnectedProject.held`) | held | — |
| Refused program (`guard.refused`, `contracts::guard::Program`, `createRefused`: a program an Agent left that the memory guard's SIGKILL did not end, shown in the Rail footer with a copied `sudo kill`) | none | — |
| Waiting Message (`Message.waiting`, `failure::waiting_reason`) | same | — |
| Alert level (`alertLevel`, `AlertLevel`, `RailNode.alert_level`, `SetAlertLevelParams`, `rail.setAlertLevel`, `Rail::set_alert_level`) | Alerts: Default, All, Quiet | — |
| Later (`later`, `NodeBase.later`, `SetLaterParams`, `rail.setLater`: the mark on a root node or an Agent that sets it aside in the Rail) | Later | — |
| Project alert level (`ProjectAlerts`, `projectAlerts`, `mayRaise`) | Alerts: All, Needs you only, Off | — |
| State alert (`StateAlert`, `stateAlert`, `state_alert`, `state-alert-clicked`) | same | notification |
| Work order | same | — |
| Instruction (`Instruction`, `InstructionRevision`, `Instructions`, `agent.instructions`, `agent_instructions`) | same | — |
| Instruction delivery (`InstructionDelivery`, `InstructionState`, `InstructionDelivery.cause`, `FIRST_PROMPT_BOUND`, `ORDER_RETRIES` (policy: write tries before a delivery is `refused`), cause `order not delivered`) | same | — |
| Done condition | same | — |
| Captured Order (`CapturedOrder`, `SetOrderParams.captured`) | same | — |
| Order title | same | — |
| Pin (`Pin`, `SpawnParams.pin`, `ContextSelf.pin`, `AgentNode.pin`: the `facts` a parent copied word for word from its moo card and an optional `draft` link, passed at spawn and kept on the child's row; read with `agent_context`'s `self.pin`; user label Pinned) | Pinned | — |
| Report check (`agent.checkReport`, `agent_check_report`, `PinCheck`, `AgentNode.pin_checks`, `PinCheck.fixed`: a parent's verdict, held, drifted or clashed, on each pin fact of a child's report, kept on the child's node; `fixed` marks a drift a later held replaced) | none | — |
| Spawn prompt | same | — |
| Clarification order | same | — |
| Skill | same | — |
| Brief | same | — |
| Context | same | — |
| Channel | same | — |
| Session restart (`ModeRestartParams`, `SessionRestart`, `agent.restartMode`, `Agents::mode_prompt`, `session_restart`, `set_session_restart`) | Restart session | — |
| Offshoot (`agent.offshoot`, `Agents::offshoot`, `Origin::Offshoot`, `Rail::place_after`, `Launcher::forking`: a new Agent that continues a stopped Agent's saved conversation under a new session id, placed right after it) | Fork | — |
| Mode first prompt (`ModePromptParams`, `RailNode.mode_prompt`, `agent.setModePrompt`) | First prompt | — |
| Claude inbox (`CoordinationSink`, `with_coordination`, `coordinate`) | same | — |
| Hand-over (`Handover`, `Agents::hand_over`, `NoteInbox::hand_over`: one Message handed to an Agent's Engine plugin, delivered only on its acknowledgement; `Typed` when no plugin takes it) | none | — |
| Stop hand-over (`StopRead`, `StopTurn`, `Agents::read_stop`, `message.stopHandover`, `rup stop-handover`: at an Engine's Stop hook, the Messages typed delivery would take go to the Engine in one reason that continues its turn, delivered only when the next Stop of that turn says so) | none | — |
| Mcp | same | — |
| Tool call | same | — |
| Stray | same | — |
| Waiting count (`RailNode.waiting`, `Messages::waiting_counts`) | `Door stopped · N waiting` | — |
| Unreachable cause (`RailNode.unreachable`, `Messages::delivery_failure`) | `can't reach <Agent>: <cause>` | — |
| Shim | same | — |
| Model | same | — |
| Effort | same | — |
| Role (`Role::ALL`: `door`, `subagent`; the kind of Agent roundup starts, which a Project's Model and Effort are set for) | same | — |
| Usage | same | — |
| Evaluator | same | — |

### Messages and Cards

| Code term | User label | Avoid |
|---|---|---|
| Thread | same | chat, main agent |
| Message | same | — |
| Urgent Message (`urgent`) | same | — |
| In-flight record (`message_flight`) | same | — |
| Restart reservation | same | — |
| Retirement reservation | same | — |
| Browser data location (`webview_data_path`) | same | — |
| Saved work (`storedValue`, `storageSchema`, `initializeStorage`, `storageProblems`, `useBrowserStorage`, `storageCopy`) | same | — |
| Draft (`draftStorage`) | Unfinished work | — |
| Typed draft (`terminal::Draft`, `Wait`: whether a Terminal's input line holds the user's unsent text, `scenarios/typed-delivery-guard.md` TG2) | Your draft | — |
| Module (`changes/modules.ts`: a changed file's directory without trailing source and test segments, read from its path) | Modules | — |
| Fold (`changes/folds.ts`: a file the user folded on its name line, kept by the App under the Agent, the file's path and its `blob` when folded, in the App family `roundup:changes-folds`; the Viewed mark it replaces is retired by CVF1a) | Fold, "Changed since you folded it" | — |
| Reason (`InboxRepeat`: equal to the last entry in the receiving inbox session; `Replaced`: a sender's oldest pending Message, dropped by its newer one at a full inbox, B9999) | same | — |
| Card | same | popup |
| Markdown | same | — |
| Owner selector (`Owner`) | owner | — |
| Actor | same | — |
| Start attribution (`StartAttribution`, `start_attribution`, `touch_creation`) | started by | — |
| Output stream (`Output`, `OutputStream`, `Terminals::subscribe_output`, `terminal.output`, `OutputStarted`, `OutputEvent`, `OutputGap`, `terminal.gap`) | same | — |
| Output window (`output_window::Window`, `TERMINAL_BYTES`, `APP_BYTES`, `terminal_output_consumed`, `OutputSubscription.consumed`: the selected output the App sent the webview that xterm has not yet parsed, bounded per Terminal and for all Terminals together) | none | — |
| Terminal scheme (`terminal.scheme`, `SchemeParams`, `Scheme`) | same | — |
| Restart core (`terminal.restartCore`, `restart_core`, `registry_unsaved`) | Restart core | — |
| RPC output intake (`Client::take_output`, `OutputFrame`) | same | — |
| Binary output frame (`rpc::output_frame`, `BinaryFrame`, `Client::take_binary_output`, `OutputParams.binary`: a Terminal's bytes as length, Terminal handle and bytes on the Daemon's socket, for a client that negotiated it) | same | — |
| Terminal handle (the number a binary output frame carries for a Terminal; the shell maps it to the Terminal id once when the subscription starts) | same | — |
| Event log | same | — |
| Event handler record (`EventHandlers`, `handleEvent`; one handler per Event name) | none | — |
| Kept Events (`SubscribeParams.kept`; `SubscribeParams.names` limits the replay to listed Event names) | same | — |
| Rail visibility (`RailVisibility`, `SetVisibilityParams`, `agent.setVisibility`, `agent_set_visibility`) | shown, internal | — |
| Rail rename (`rail.renamed`, `RailRenamed`) | same | — |
| Regenerate name (`rail.regenerateName`, `RegenerateNameParams`; the Rail row item that asks one model call for a name from the conversation) | same | — |
| Removal failure (`rail.removalFailed`, `RailRemovalFailed`, `causes`, `RemovalCause`, `RemovalStep`) | same | — |
| Event number (`seq`) | same | — |
| Event head (`head`) | same | — |
| Output log | same | — |
| Read cursor (`reader`) | same | — |
| Reach (`Agents::guard_reach`) | same | — |
| project.requested | none | — |
| Touch | same | — |
| Provenance | same | — |

### Daemon and Extensions

| Code term | User label | Avoid |
|---|---|---|
| CI Agent (`CiPayload`, `rupd --ci`) | CI Agent | — |
| Ticket (`extensions/jira` `Ticket`: one Jira issue the Jira Extension reads over REST; never a Todo) | Ticket | — |
| Sprint (`extensions/jira` `Sprint`: the active Jira sprint, drawn as a board) | Sprint | — |
| Backlog (`extensions/jira` `Read.backlog`: Tickets in no Sprint, drawn as a list) | Backlog | — |
| Filter (`extensions/jira` `Filter`: `mine` for Tickets assigned to the owner plus unassigned ones, or `all`; kept in `$.store` per Project) | Filter | — |
| Store revision (`storage::revision`, `rpc::Module::revision`, `provenance::Touches::revision`, `Rail::revision`, `herdr::Conn::machines_revision`, `machine_list_since`: a counter that moves on every write to a store and on no read; a pass that holds it reads the store again only when it differs) | none | — |
| Machine (`Machine`, `machine.list`, `machine.add`, `machine.remove`, `machine.update`, `machine.install`, `Installed`, `machine.sshHosts`, `MachineList`, a Machine's `outdated`, `project.setMachine`, a Project's, Agent's or Terminal's `machine`, a Machine's `reachable`) | same | — |
| Place (`Place`, an Agent's `place`: `github-ci {repo, run, branch}` for a CI Agent, absent for this Mac or a Machine; `agents::CiAgent`, `Agents::ci_agent`, `Agents::ci_status`: the Rail node a CI report makes and the Status Kind it sets) | none | — |
| Continue here (`agent.continueHere`, an Agent's `can_continue_here`, `Agents::continue_ci`: stop a CI Agent as Stop does, then resume its saved conversation in a Worktree on its branch; the Extension's switch `continueCiOnMac`) | Continue here | — |
| CI note (`AgentNode.takes_notes`, `ci_notes`: a note to a running CI Agent, pushed to `refs/roundup/notes/<run key>/<n>` and given to the Agent once when its turn ends; `takes_notes` says on a CI Agent's node whether the Project's switch lets it take one) | Note to a running CI Agent | — |
| Exec (`herdr::Conn::exec`, `worktree::Machines`) | same | — |
| Clone (`machine clone`: the copy of a Project's repository roundup makes on a Machine other than the folder's, from the folder's `origin`, MC88) | none | — |
| Move (`agent.move`: stop an Agent on its Machine and resume the same Agent and conversation on another, MC89) | Move to | — |
| Bridge (`Bridges`, `bridge::Link`) | same | tunnel |
| Share (`share` module, `share.*`: a Workstream the owner shares with Guests over Tailcat, reached through the Bridge) | Share | invite, collaborator, member |
| Share pipe (`rup share-pipe`: what `tailcat serve exec` runs to join a peer to rupd's socket, naming the peer key in its first line) | none | tunnel |
| Share link (`ShareLink`: the link that lets a person knock; it admits nobody, takes no new knock after 7 days or once revoked, and accepted Guests stay) | Share link | invite |
| Knock (`Knock`, `share.knock`, `share.prove`: a person's request through a Share link, proving their GitHub login with an ssh key GitHub lists) | Knock | invite |
| Knock words (`KnockWords`: the 4 words both screens show, which the owner compares before accepting) | Compare 4 words | — |
| Guest (`ActorKind::Guest`: an accepted person, named by GitHub login, whose Agents run on their own Mac and login) | same | collaborator, member |
| Open (`Opened`, `OpenKnock`, `OpenState`, `share.open`, `share.withdraw`: a Guest's own Knock through a Share link on their Mac, which `share.withdraw` ends while it waits) | Join | invite |
| Shared copy (`ShareCopy`, `share.copy`: the joined Guest's copy as last pushed, the time it arrived and whether the Link to the owner's Mac is up) | Shared Workstream | — |
| Guest edit (`share.edit`, `EditParams`, `Edited`: a Guest's Pad, Todo or Message call, made on the owner's Mac under the Guest's login, failing with the owner's Mac unreachable when the Link ended) | Edit | — |
| Guest Agent row (`GuestAgent`, `share.agents`: an owner's or Guest's Agent as a Guest sees it, with name, status, GitHub login and Mac name, and no Terminal) | Agents row | collaborator, member |
| Spool (`rup`'s `spool`, `~/.rupq/spool`) | same | — |
| Away (a Machine's `away`) | away | — |
| Daemon | same | — |
| Naming settings (`NamingSettings`, `daemon.getNaming`, `daemon.setNaming`, `automatic_renaming`, `naming_guide`, `naming_settled`, `naming_settings`) | Automatic renaming, Naming guide | — |
| Link (`link.read`) | same | — |
| Walk (`walk` link kind, `Walk`, `walkSteps`) | walk | — |
| Restore link (`restore` link kind, `LinkContent::Restore`, `RestoreItem`, `RestoreHost`, `Daemon::restore_items`, `deliverables::project`) | Restore cleared work | — |
| Server list (`servers::Server`, `ServerList`, `agent.servers`: the loopback addresses an Agent's own reply named, that a process of the same Agent still listens on, last address per port; `agents::servers`) | server (a link in the strip over an Agent's Terminal) | — |
| Servers event (`servers::ServersEvent`, the `agent.servers` event: sent only when an Agent's server list changes; the App reads `agent.servers` on it) | server (a link in the strip over an Agent's Terminal) | — |
| Resources changed (`agent.resourcesChanged` event, `EventData::AgentResourcesChanged`, `ResourcesChangedEvent`, `Daemon::push_resource_changes`, `Daemon::resources_changed`, `Sampler::changed`: the Daemon's push that an Agent's memory, CPU, disk or Mac load moved; carries the Agent's id and its Mac load, never the other numbers) | same | — |
| Mac overload (`MacLoad`, `mac.load`, `mac.loadChanged`, `Sampler::set_mac`: the Mac has far more work than its cores can run, by the 1- and 5-minute load averages; the Daemon keeps it from tick to tick) | overloaded | — |
| Mac load (`AgentLoad`, `LoadLevel`, `LoadProgram`, `rupd::load`, `Daemon::start_mac_load`, `Sampler::set_loads`, `agent.loads`, `FseventsdBlame`: how hard an Agent's programs load a busy Mac, and whether its Worktree feeds a hot `fseventsd`; read only while the 1-minute load average is above the core count) | High, Heavy; Loading the Mac | — |
| Context menu (`show_context_menu`, `MenuItem`, `MenuEntry`, `Item`, `project_kind`, `context_menu`) | same | — |
| openTarget | none | — |
| pathHome (`path_home`, `first_home`: which home of a printed path holds a file) | none | — |
| open_in_editor | none | — |
| Code editor (`codeEditor`, `list_editors`, `EditorChoice`) | Code editor | — |
| Extension | same | — |
| Hook | same | — |
| Panel (`contracts::extension::Panel`, `Element`: an Extension's data, a root and elements by id, drawn by roundup's own components) | panel | — |
| Extension capability (`Capability`: `panel`, `service`, `agents.place`, `agents.settings`, `asks`, `todos.own`; an Extension's `uses`, roundup's `hello.offers`) | none | — |
| Panel catalogue (`contracts::extension::COMPONENTS`, `Element`: the thirty-five kinds a panel names, the first seven and `wait-row`, `step-track`, `decision-head`, `fact-row`, `value-chip`, `choice-row`, `error-excerpt`, `action-bar`, `history-fold`, `sentence`, `statechart`, `columns`, `card`, `sheet`, `header`, `segments`, `list`, `list-row`, `key-hints`, `path`, `split`, `facts`, `fold`, `details`, `select`, `toggle`, `text-area`, `progress`; HU202's `SelectOption`, `MAX_TEXT_AREA`, a `text`'s `quiet`, `error` and `link`, a `button`'s `off` and `main`, a `segments`' `off`, a `facts` row's `link`, a `path` step's `note_link` and a `wait-row`'s `second` and `count`; HU216's `split` `left` and `right`, a `path` step's `id`, `children`, `show`, `open`, `button`, `file`, `StepShow`, `ButtonAfter`, `StepButton`, `PathFile` and the marks `skipped`, `added` and `at-fault`; HU209's `path` step `keeps`; HU229's `details` (a summary and the elements under it) and a `value-chip`'s `copy`; HU154's `PathStep`, `PathMark`, `PathAt`, `PathLink`, `FactLine`, a `wait-row`'s `mark`, `sentence`, `holder` and `age`, and the caps `MAX_PATH_STEPS`, `MAX_FACTS`, `MAX_URL`; EP40–EP45's `Segment`, `Tally`, `Tick`, `Peek`, `PeekFact`, `KeyHint`, `Look`, `Stage`, `ItemMark`, `mark`, `count`, `start`, `end`, `aside`, `look`, `stage`, `tick`, `peek`, `key`, `keys` and the caps `MAX_CONTROLS`, `MAX_SEGMENTS`, `MAX_TALLIES`, `MAX_PEEK_FACTS`, `MAX_KEY_HINTS`; EP30–EP32's `Column`, `Slot`, `MenuItem`, `SheetSend`, a `menu`, a `sheet`, `slots`, `cards`, `fields`, `send`, an `input`'s `value`, HU209's `input` `action` and the caps `MAX_COLUMNS`, `MAX_COLUMN_CARDS`, `MAX_SLOTS`, `MAX_MENU_ITEMS`, `MAX_MENU_DEPTH`, `MAX_SHEET_FIELDS`; EP33's `columns` `drop`; EP25's `states`, `arrows`, `visits`, `taken`, `current`, `ChartState`, `ChartArrow`, `ChartTone` and the caps `MAX_CHART_STATES`, `MAX_CHART_ARROWS`; EP26–EP29's `skipped`, a `wait-row`'s `track` and `Shade` `accent` and `green`; EP24's `parts`, `SentencePart`, `link` and a `wait-row`'s `chip` and `tone`; their fields `icon`, `selected`, `steps`, `at`, `passed`, `question`, `reason`, `glyph`, `mono`, `note`, `tone`, `pick`, `run`, `beat`, `first`, `hidden`, `full`, `default`, `outcomes`, `recent`, `earlier`; the closed enums `Icon`, `Glyph`, `Shade`, `Settling`; the caps `MAX_EXCERPT`, `MAX_STEPS`, `MAX_OUTCOMES`, `MAX_RECENT`) | none | — |
| Render (`panel.click`, `panel.read`, `panel.changed`, `PanelClick`, `CurrentPanel`, `panel_render`: one drawing of an Extension's panel, numbered from a counter in `project.db` that never repeats; a click names the render it pressed) | none | — |
| Ask frame (`ToExtension::Ask`, `Placement::Extension`, `asks`, `AskAction`: the `ask` frame rupd writes to an Extension for an Ask the attested App sent to its Mode; the capability `asks`; an `ask` field of a button's action that opens the Ask bar on an item) | none | — |
| Answer action (`AnswerAction`, `{answer: {todo, choice}}`: an `answer` field of a button's action; the App's press answers the Todo's open question through `todo.answer` and sends no `click` frame; `Modes::answer_open`: an Ask naming a Todo with the Extension's question open answers it) | none | — |
| Open action (`OpenAction`, `{open: {agent}}`: an `open` field of an action in a `step-track`'s `actions`, and of a `statechart`'s state; the App's press opens that Agent's view and sends no `click` frame) | none | — |
| Lease and Hold (`todos::Lease`, `Judge`, `LEASE_MS`, `Todos::lease`, `Todos::advance`, `Lapsed`, `todo_lease`, `ToExtension::Todo`, `TodoEvent`, `ToExtension::Agent`, `AgentEvent`, `AgentResult` (HU4b: the `agent` frame that says an Agent the Extension started ended), `StallCause`, `AgentEvent::Stalled`, `Agents::observe_stall`, `StallObserver` (HU140: the `agent` frame that says an Agent the Extension started never started, sits on a startup question or has gone quiet, with its `cause`), `Capability::TodosOwn`: the lease an Extension granted `todos.own` holds on a Todo it owns, counted in roundup's running time and lapsing after `LEASE_MS` with no renewal; a hold is one stretch of ownership with its own id, and `handed_by` is who made the Extension owner) | none | — |
| Ready change (HU27: `ReadyChange`, `TodoEvent::Ready`, `CiKind::Ready`, `Writer::tell_ready`, `Reports::take_told`: a CI step pushed its branch and could not open the pull request, so roundup tells the owning Extension, which opens it through the user's `gh`) | none | — |
| PR report (HU148, HU149: `PrReport`, `PrStanding`, `FailedCheck`, `TodoEvent::Pr`, `Notice::pr`, `Todos::tell_pr`, `Watch::heard`: what the Daemon tells the owning Extension about the pull request linked to its Todo, once for each change and once at its end) | none | — |
| Todo question (`todo.ask`, `todo.answer`, `AskParams`, `AnswerParams`, `Question`, `Fact`, `todo_question`, `Todos::take_notices`, `Notice`, `TodoEvent::Taken`, `TodoEvent::Answered`: the comment on a Todo's thread that its holder posted to ask the user, with its choices and at most four facts; it is open until the user's answer or an owner change closes it) | Question | — |
| Extension approval (`extension.approve` behind `Gate::Attested`, `extension.capabilities`, `ExtensionCapabilities`, `ApproveParams`, `Conn::settings_granted`, `extensions::approvals`: the owner's attested grant of `panel`, `agents.place` and `agents.settings` to one Extension folder, name and set of capabilities asked) | none | — |
| Extension setting (`extension.settings`, `extension.setSetting`, `extension.setOn` behind `Gate::Attested`, `SettingDecl`, `SettingKind`, `SettingValue`, `SettingsRead`, `ExtensionSettings`, `LastAnswer`, `DecideVerdict`, `extension.answered`, `SetSettingParams`, `SetOnParams`, `SetOnResult`, `extension_on`, `extension_setting`, `$.settings`, `$.settings.secret`, `settings_secret`, `extensions::settings`: what an Extension's manifest declares in `settings`, its values and its on or off kept per Project by Extension folder; an Extension that declares settings, or ships with roundup, runs only where it is on; `$.settings.secret` alone reads a secret's value, when the feature that needs it runs) | none | — |
| Extension frame (`FromExtension`, `ToExtension`, `contracts::extension::schemas`: every JSON line between rupd and an Extension) | none | — |
| User action (`UserAction`, `action.userList`, `action.userChanged`) | action | — |
| Extension host (`crates/rupd` `src/extensions/`, `extension.problem`) | none | — |
| Config (`crates/rupd` `src/config.rs`, `config.read`, `config.changed`, `config.problem`, `ConfigState`) | none | — |
| Wiring (`agents::Wiring`, `Naming`, `Delivery`, `Quiet`) | none | — |

### Design system

| Code term | User label | Avoid |
|---|---|---|
| Token (`--button-accent-fill`, `--button-key-ink`, `--doodle-ground`) | same | — |
| Text selection Token (`--text-selection`, `--text-selection-ink`) | same | — |
| Section head | same | — |
| Signifier | same | — |
| Button kind | same | — |
| Check | same | — |
| Held-out screen | same | — |

### The loop

| Code term | User label | Avoid |
|---|---|---|
| Work Issue | same | — |
| Stranger (anyone but the user and the loop Apps) | same | — |
| Builder | same | — |
| Design critic | same | — |
| Screen | same | — |
| Code PR | same | — |
| Ready PR | same | — |
| Parked PR (`park`, `Parked:`) | same | — |
| Build file | same | — |
| Loop machinery | same | — |
| Capture | same | — |

### Todo history

| Code term | User label | Avoid |
|---|---|---|
| Todo deletion redo (`RedoParams`, `todo.redo`, `Deletion.restoration`) | Redo | — |
| History (`History`) | same | — |
| Get History (`todo.getHistory`) | same | — |
| Values (`Values`) | same | — |
| Captured Change (`expected_change`) | same | — |
| Change (`Change`) | same | — |
| Handed (`Handed`, `todo.listHanded`, `TodosState.handed`) | same | — |
| Hand-off (`todo.hand`, `HandParams`) | same | — |
| Read History (`todo.readHistory`, `ReadHistoryParams`) | same | — |
| Tick box (`TickBox`) | same | — |

### App component layer

| Code term | User label | Avoid |
|---|---|---|
| Dialog | same | — |
| AlertDialog | none | — |
| Menu | same | — |
| Tooltip | same | — |
| Tabs | same | — |
| IconButton | none | — |
| TreeView | none | — |
| Sortable | same | — |
| Sortable drop | same | — |

### Keyboard registration

| Code term | User label | Avoid |
|---|---|---|
| KeyScope (`KeyScope`, `historyRegion`) | none | — |
| registerKeys | none | — |
| chordsFor | none | — |
| Leader | same | — |

### Named actions

| Code term | User label | Avoid |
|---|---|---|
| Named action (`NamedAction`, `ActionName`, `ActionArg`, `runAction`) | action | — |
| Action list (`action.list`, `rup actions`; `extensionsOnly` lists Extension commands without the App) | actions | — |
| Action run (`action.run`, `rup do`, the Extension-command tool `extension_run`) | do | — |
| Action answerer (`action.serve`) | none | — |
| App closed (`APP_CLOSED`) | none | — |
| Not sent (`NOT_SENT`) | none | — |

### Ask placement

| Code term | User label | Avoid |
|---|---|---|
| PR watch (`pr_watch`, `PrWatch`: the Project's record of an open PR, its owner Agent and the last state noted) | none | — |
| PR need (`RailNode.pr_need`, `PrNeed`: the Rail row's word for a PR that needs its owner) | Has conflicts, Behind its Base, Checks failed | — |
| Refusal (`WorktreeState.github_refusing`: GitHub turns the Daemon's calls away for a rate limit, and one growing wait holds every Worktree and PR watch read, `GithubWait`) | GitHub is refusing calls | rate-limit error |
| CI loopback (`ci_loopback`, `Attempts`, `Outcome`, `Step`, `PrReader`: a watched PR's finished required checks, the count of failing heads and the conditional reader; three failing heads stop the notes) | PR checks failed | — |
| Ask (`ask::Ask`, `Asks`, `SendParams`, `PickParams`) | same | — |
| Ask submission (`AskSubmission`, `submission`) | same | — |
| Ask outcome (`AskOutcome`) | same | — |
| Ask part (`AskPart`, `ask::State`) | same | — |
| Ask acknowledgement (`AsksState.acknowledged`) | none | — |
| Placement (`Placement`, `Destination`, `Target`) | same | — |
| Placement request (`placement::Request`, `EarlierAsk`) | same | — |
| Placed part (`PlacedPart`, `PlaceParams`, `ProjectTree`, `ask.place`) | same | — |
| Placement call (`PlacementCall`, `Agents::placement_call`) | same | — |
| Decider (`Decider`, `Point`, `Toggles`, `Provider`: the one seam every typed model call asks; the stop judge, Placement, the start screen and the screen-ask are its decision points, each off unless its Extension's manifest says otherwise, with a shadow mode that writes `decide.log`) | same | — |
| Decide frame (`decide`, `decided`, `Question`, `Answer`, `Capability::Decide`: ED1, ED4; rupd writes typed Choice, Score and yes/no questions to an Extension granted `decide`, which answers each with its probabilities and a `confidence`) | same | — |
| Ask guess (`ask::guess`, `ask::Guess`, `ask.guess`, `GuessCall`, `Agents::guess_call`) | same | — |
| Deliverable | Made | — |
| Completion (`Completion`, `AgentCompleted`, `agent.completed`, `Agents::turn_identity`) | same | — |
| Publication fact (`DeliverablePublished`, `deliverable.published`) | same | — |
| Publication change (`DeliverableChanged`, `deliverable.changed`) | same | — |
| Publication target (`PublicationTarget`) | same | — |
| Published target (`PublishedTarget`, `ExternalAvailability`) | same | — |
| Resolution (`Resolution`, `UnavailableCause`) | same | — |
| Result report (`ResultReport`, `ReportParams`, `message.report`) | same | — |
| Result confidence (`ResultConfidence`, `ConfidenceLevel`) | same | — |
| Result check (`ResultCheck` with its Pad pick `pad-pick`, `ResultObservation`) | same | — |
| Continuation (`ContinuationAction`, `ContinuationChoice`, `Reconciliation`, `ResumeWorkParams`, `message.reconcileWork`, `message.resumeWork`) | same | — |
| Session command (`SessionCommand`, `SessionCommands`, `agent.commands`, `Observation::Commands`) | same | — |
| Delivery retry (`message.retryDelivery`) | Retry | — |
| Unsent Messages (`message.dropUnsent`, `UnsentNotes`) | unsent, Discard, It arrived | — |
| Send now (`message.sendNow`, `UnsentMessage`) | Send now | — |
| Resent (`Message.resent`) | Resent | — |
| Progress (`Progress`, `ProgressParams`, `ResultProgress`, `message.progress`) | same | — |
| Collapsible | same | — |
| Canonical Project path (`canonicalProjectPath`, `canonical_project_path`, `ProjectsState.opened`) | same | — |
| Project menu (`MenuHints`, `ProjectMenu`, `projectMenu`, `select_project_menu`, `selectProjectMenu`, `onProjectPage`, `projectPageSchema`, `project_menu_hints`) | same | — |
| Exit button (`ExitButton`) | same | — |
| Native question (`NativeQuestion`, `App.ask`, `NativeAlert`, `RemovalQuestion`, `RemovalAnswer`, `NativeAnswer`, `suppressible`, `App.askRemoval`, `ask_removal`, `removal_alert`, `ask_question`, `question_alert`) | same | — |
| Shared floating surface (`Dialog`, `--surface`, `--button-neutral`, `--button-accent-ink`, `--radius-pill`) | same | — |
| Import exclusion cause (`ImportExclusionCause`, `ImportExclusion.cause`) | same | — |
| Import failure (`ImportFailure`, `ImportOutcome.error`) | same | — |
| Import disposition (`ImportDisposition`, `outcome`) | same | — |
| Final text (`FinalText`, `FinalTextKind`, `final_text`) | none | — |
| Bounded text (`Text`, `OperationKey`) | same | — |
| Idle evidence (`record_idle_evidence`, `recordIdleEvidence`, `IdleEvidence`) | same | — |
| Daemon recovery (`DaemonExited.recovery`, `DaemonExit.recovery`) | same | — |
| Lock holder (`LockHolder`, `rupd::data::lock_holder`, `stop_stuck_daemon`, `stopStuckDaemon`, `DAEMON_STUCK`, `DaemonExit.reason`: the process `rupd.lock` names, and the App's word for one that does not answer) | Daemon not responding, Stop the stuck Daemon and open | — |
| Native integration (`native`, `Preferences`, `Missing`) | same | — |
| Todo deletion (`DeleteParams`, `Deletion`, `DeletionParams`, `DeletionState`, `todo.deletion`, `todo.restore`, `todo.restored`, `deleteTodos`, `Todos::delete_in`, `Todos::restore_with`) | same | — |
| RPC error data (`RpcErrorData`) | same | — |
| Thrown outcome (`outcomeOf`) | same | — |

### Pad restoration

| Code term | User label | Avoid |
|---|---|---|
| Storage recovery (`StorageRecovery`, `storageRecovery`, `retainedStorage`) | same | — |
| Project schema crate (`storage`, `storage::connect`, `storage::fixture`, `Word`, `Json`) | none | — |
| Capture panel (`CapturePanel`, `CapturePanelState`, `register_capture`) | same | — |
| Capture presentation (`CapturePort`, `CaptureState`, `CaptureAction`, `captureStateSchema`, `captureActionSchema`, `CapturePanel` in the App, `control` in the capture-panel plugin) | same | — |
| Native material (`Material`, `native_material`, `followMaterial`, `watch_transparency`, `--material-tint`) | same | — |
| Native open (`NativeOpen`, `nativeOpenSchema`, `onNativeOpen`, `nativeOpen`, `native_open`) | same | — |
| Pad deletion operation (`DeleteParams`, `Deletion`, `DeletionId`, `GetDeletionParams`, `pad.delete`, `pad.getDeletion`, `pad.restore`, `pads::retain`, `pads::restore`) | Delete, Undo | — (not a name: same-name recreation) |
| Pad deletion redo (`RedoDeleteParams`, `restoredOperation`, `restored_operation`, `expectedHome`, `expected_home`, `pad.redoDelete`) | Redo Delete Pad | — |
| Pad order (`pad.reorder`, `pad::ReorderParams`) | same | — |

### First-run facts

| Code term | User label | Avoid |
|---|---|---|
| Recent Projects (`recent_projects`, `recentProjects`) | Recent folders | — |
| Claude binary (`claude_binary`, `claudeBinary`, `ClaudeBinary`, `claudeBinarySchema`) | claude | — |
| GitHub status (`gh_status`, `ghStatus`, `GhStatus`, `ghStatusSchema`) | gh | — |
| OpenCode binary (`opencode_binary`, `opencodeBinary`, `OpencodeBinary`, `opencodeBinarySchema`) | opencode | — |
| Project task (`project_task`, `supervise`, `Supervisor`, `Command`, `Access`, `Attachment`, `Pump`) | none | — |
| Open cause (`OpenCause`, `User`, `Restore`) | none | — |

| Undo refusal (`RpcErrorData::UndoParent`, `UndoIdentity`, `UndoPadName`, `RpcError::undo_parent`, `undo_identity`, `undo_pad_name`) | same | — |
| Undo history (`createUndo`, `ProjectDrafts.undo`, `state/undo.ts`: the per-Project stack of removals the App can undo and redo) | Undo, Redo | — |

| Menu-bar mark (`MenuBar`, `MenuBarAction`, `menuBarActionSchema`, `setMenuBar`, `onMenuBarAction`, `watchMenuBar`, `showWindow`, `menu_bar`, `set_menu_bar`, `menu-bar-action`) | same | — |

| Dock menu (`DockMenu`) | same | — |

### Pad formatting

| Code term | User label | Avoid |
|---|---|---|
| Pad colour (`padColour`, `padColours`) | Text colour | — |
| Pad highlight (`padHighlight`) | Highlight | — |
| Pad callout (`padCallout`, `calloutKinds`) | Callouts | — |
| Pad format Markdown (`padFormatMarkdown`) | none | — |
| Code colours (`codeColours`, `languages`) | none | — |
| Pad colour Tokens (`--pad-blue`, `--pad-green`, `--pad-amber`, `--pad-purple`, `--pad-highlight`, `--pad-highlight-ink`) | none | — |

### Board

| Code term | User label | Avoid |
|---|---|---|
| Board (`boards::Boards`, `board.read`, `board.edit`, `board.presence`, `board.changed`, `board::Board`, `EditParams.expectedRevision`: one shared canvas per Workstream, keyed by `home`, the Rail id of the owning Workstream; a Board's Revision starts at 1 and rises with each edit that changed it) | same | whiteboard |
| Board item (`contracts::board::BoardItem`: its Excalidraw `element` as JSON, which the Daemon stores unchanged and never reads, and the `owner` the Daemon stamped; the `update` op replaces the element) | item | — |
| Kept lock (`BoardItem.locked_by`, `locked_at`, the `lock` and `unlock` ops: the lock the holder keeps on an item; another Actor's move, delete or lock is FORBIDDEN) | Kept lock | — |
| Working hold (`board.presence` `holding`: a Board item an Actor's live gesture holds, said in presence only) | holding | — |
| Presence (`board.readPresence`, `board::Presence`, `board::PresentActor`, `boards::PresenceEntry`, `boards::presence_of`, `boards::PRESENCE_TTL_MS`: an Actor's 30-second presence for one Board, which shapes it holds, what it is doing and its `age_ms`, kept in memory and never stored; an Agent's `board.edit` refreshes its own) | same | heartbeat |
| Board library (`board.library`, `board.readLibrary`, `board.saveLibrary`, `board::Library`, `board::LibraryItems`, `LibraryParams`: the user's one set of shapes, the same on every Board of every Project, kept by the Daemon as Excalidraw's `.excalidrawlib` file beside the Projects; until the first save it is the sets the App bundles under `apps/desktop/src/boards/library/`) | library | — |
| Library item (`board::LibraryItem`, the `place` op: a group of Excalidraw elements with an `id`, an optional `name` and the size of its bounds; `place` adds its elements as Board items the caller owns; the App's `CanvasOp` is every op but `place`, which only an Agent sends) | same | — |
| Board note (a note pinned to one or more Board items, kept in the App until the Board's own Agent has it; never stored by the Daemon) | note | — |

**Attested connection.** A connection to the Daemon that sent `app.attest` with the secret the Daemon wrote at its start, which only the App that started it holds (`scenarios/extension-panels.md`, EP1). A method behind `Gate::Attested` is `FORBIDDEN` on any other connection.

**Lane.** One of four fixed bounds on blocking work in `agents::lane`: git reads (4 permits), folds (3), deletes (1 worker, low priority) and the ping's wait for the Rail (1). A job with a key already running joins it; a lane keyed by Agent id runs that Agent's jobs in order (`scenarios/blocking-lanes.md`, LN11662).

**Unshown.** A side of a Changed file's comparison that the Daemon holds back and answers with its reason (`nested`, `permission` or `oversize`) in place of refusing the file (`scenarios/ui-changes-opens.md`, CHO1b). The App tells the reason in plain words.
