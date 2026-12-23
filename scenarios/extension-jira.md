# The Jira Extension shows the sprint as a board and the backlog as a list, and hands a ticket to an Agent by right-click (JR1–JR27)

Module: `extensions/jira` (new), with `docs/extension-interface.md` and `GLOSSARY.md`. Ids: JR1–JR27. Principles: P3, P14, P16 (`PRINCIPLES.md`); EP9, EP10, EP13, EP30–EP32 (`scenarios/extension-panels.md`). Work order: [#11384](https://github.com/saadshahd/roundup/issues/11384) (JR1–JR9); JR10–JR15 and JR16–JR21 follow in child Issues, each blocked by the one before and naming its ids. Tests ship with the implementing Issue.

Decided by the owner (2026-12-20), verbatim: "we need a board that it's backend is jira - and that is not related to dos - all what I need is to be able to right click ticket and send it to an agent or start an agent to deliver the ticket"; confirm first: "Show first"; "srpint tickets, and backlog list to be able to add to sprint or ask agents to pull from it into sprint, and filter mode to show all what is assigned to me + unassigned todos, that default - with an all mode thhat shows all the spint tickets" ("unassigned todos" read as unassigned Jira tickets).

- The Extension is `extensions/jira`, `uses: panel, service, agents.place`, on its own Mode. It reads and writes Jira only through Jira Cloud's REST API on the owner's own site, signed in with the owner's email and API token. The owner enters both once in Jira's Settings, and the token is kept in the Keychain (XM6). Amended 2026-12-22: the owner's company blocks the sign-in of `twg`, Atlassian's CLI, and its token route fails on the work network; asked what to try next, the owner picked "Test an API token (Recommended)", then pasted "All 7 Jira Cloud REST GETs returned HTTP 200 with your API token."
- No Jira ticket becomes a Todo, and the Todos list never changes.
- Precedence: when a design check reads one of these as a defect, change how it is drawn, never the decision.

New terms (Ticket, Sprint, Backlog, Filter) enter `GLOSSARY.md` in the implementing PRs.

## Checks on main

1. `scenarios/extension-panels.md`, headings `EP30`, `EP31` and `EP32`: the columns, the menu and the confirm sheet the panel is drawn with.
2. `scenarios/extension-panels.md`, headings `EP9`, `EP10` and `EP13`: one click per render, no alert outside the Mode, and Agents placed under the Extension's Mode.
3. `extensions/hum/rup-extension.json`: the manifest shape (`uses`, `commands`) the Jira manifest follows.
4. `extensions/hum/src/panel.ts`, function `panelOf`: how an Extension builds a `Panel` the test reads.

## Reading Jira over REST

**JR1 every call to Jira is one signed request to the owner's site.** Given `extensions/jira/src/rest.ts` and the settings `site`, `email`, `projectKey` and `apiToken` (a `secret`), when the Extension reads Jira, then each call is a GET over https to that site alone, signed with Basic auth of the email and token (`jr1_every_call_is_a_signed_get_to_the_owners_site`), and no log line, store key or panel holds the token (`jr1_the_token_is_a_secret_setting_and_reaches_no_store_log_or_panel`). The token is read with `$.settings.secret` only when Jira is read, never when the Extension starts (XM25; `jr1_the_token_is_read_only_when_jira_is_read`). Tests use fixtures of the REST answers, never a real site. Failures (`jr1_each_failure_is_named`):

| What happens | The module returns |
|---|---|
| a setting is empty | `unset`, naming each, and no call |
| 401 | `signed-out` |
| 403 | `forbidden` with Jira's first error message |
| no answer in 30 s, or the network fails | `unreachable` with the site and the cause |
| the site's certificate is not trusted | `untrusted` with the site and the cause |
| any other status, or an answer that is not the JSON the module reads | `failed` with Jira's first error message, else the path |

**JR2 without settings or a sign-in the panel is one row.** Given `unset` or `signed-out` (JR1), when the panel shows, then it holds one `text` row that names Jira's Settings, and for `unset` each missing setting, with no board, no list and no button that calls Jira, and raises nothing outside its Mode (EP10; `jr2_a_missing_setting_or_refused_token_shows_one_row`). Given `forbidden`, `unreachable`, `untrusted` or `failed`, the row says what failed in one line (`jr2_a_failed_call_shows_its_line`). The row's words are the user's observation (policy).

**JR3 the sprint's tickets sit in three columns by status category.** Given the active sprint's tickets, when the panel shows, then a `columns` element (EP30) holds `To do`, `In progress` and `In review`, each ticket in the column of its Jira status category (`new` in To do, `indeterminate` in In progress, whatever its team calls the state), except that an `indeterminate` ticket whose status name contains `review` or `verify` in any case sits in In review; `done` tickets are drawn as one count and no card (`jr3_tickets_sit_in_columns_by_status_category`, `jr3_a_review_named_status_sits_in_review`, `jr3_done_is_a_count_not_cards`).

**JR4 the header names the sprint, its end and its points.** Given the active sprint, when the panel shows, then its heading holds the sprint name, its end date and the points of its tickets (`jr4_the_header_shows_name_end_and_points`). Jira's REST API gives a sprint no capacity, so none is shown. No cost, price or token number is shown (P14, EP10; policy).

**JR5 a card holds a title and fixed slots.** Given a ticket, when its card is drawn, then the title is the ticket's summary and the slots, in order, are the status button, the key, the linked Agent's name (empty when none), the points, the assignee's name and the Agent's state dot (a `chip`, EP30), at most six, and an empty value keeps its slot (`jr5_a_card_has_title_then_six_slots_in_order`). A ticket whose state changes repaints its slot in place: the element ids of the other cards and slots are unchanged between two renders (`jr5_a_change_repaints_one_slot`). Title length and the two-line cut are the App's drawing (EP30).

**JR6 the Filter decides which tickets show.** Given the default Filter, when the board draws, then it shows tickets assigned to the owner (the account of the API token) and unassigned ones, and one count `N hidden` for the rest; given `All`, then every sprint ticket shows and no count (`jr6_the_default_shows_mine_and_unassigned`, `jr6_all_shows_every_sprint_ticket`). The Filter is two buttons in the heading, kept in `$.store` per Project, and the default is the first one (`jr6_the_filter_survives_a_restart`).

**JR7 the backlog is a list of tickets in no sprint.** Given tickets in no sprint, when the panel shows, then a list holds one `wait-row` each, with the key, title, linked Agent, points, assignee and state dot, and a tick box (`jr7_the_backlog_is_one_row_per_ticket`). A ticket in a sprint is never in it (`jr7_a_sprinted_ticket_is_not_backlog`). Rows left out are counted (JR23).

**JR8 an Agent is linked to a ticket by its key.** Given an Agent started or sent a ticket by this Extension, when the panel shows, then the card and the row name that Agent and show its state dot; the link is kept in `$.store` by ticket key and dropped when the Agent is gone (`jr8_a_linked_agent_shows_on_its_ticket`, `jr8_a_gone_agent_drops_its_link`).

**JR9 the panel refreshes when its Mode is selected and on a timer while selected.** Given the Mode is selected, when it becomes selected, then the Extension reads Jira once and shows; while it stays selected it reads again every 60 s; when it is not selected it reads nothing (`jr9_selecting_the_mode_reads_once`, `jr9_a_timer_reads_while_selected`, `jr9_nothing_is_read_while_unselected`). When the Mode is deselected and selected again while a read is in flight, then one more read runs after it ends and shows (`jr9_reselecting_during_a_read_reads_again`). A re-read changes only the cards whose ticket changed (JR5). A refresh raises no alert, Toast, badge or count (P16, EP10; `jr9_a_refresh_raises_nothing`).

**JR23 every ticket is read, and the panel says what it leaves out.** Given a sprint or backlog longer than one page of Jira's answer, when the Extension reads, then it reads every page (`jr23_every_page_of_the_sprint_and_backlog_is_read`). Given more tickets than a panel's 500 elements hold, then the panel draws every shown sprint ticket, the backlog's first rows in Jira's order, and one line `N more in Jira` (`jr23_the_panel_holds_every_sprint_card_and_counts_the_backlog_left_out`); with 10 Agents a card's Send entries give way to the cards, never the reverse (`jr23_ten_agents_still_fit_a_panel`); a summary longer than a panel's text is cut (`jr23_a_long_summary_is_cut_to_what_a_panel_holds`). The board read is the project's first one that is not `kanban`, so a team-managed (`simple`) board works, and the first active sprint on it (`jr23_the_projects_own_sprint_board_is_read`). With no active sprint the heading says so and the backlog still shows (`jr23_no_active_sprint_still_shows_the_backlog`).

**JR24 points come from the field the board uses.** Given the board's configuration names an estimation field, then a ticket's points are that field; else the story-point field scoped to the board's project; else an unscoped one (`jr24_points_come_from_the_board_then_the_project_then_the_site`). With none, the board is drawn without points (`jr24_no_points_field_still_draws_the_board`). When the field list cannot be read, the board is drawn without points and the next read looks again (`jr24_a_failed_field_read_draws_the_board_and_is_tried_again`).

**JR25 an Extension reaches the network as the Mac does.** Given the Daemon has `HTTPS_PROXY` or `NO_PROXY` in its environment, when an Extension calls `fetch`, then the call goes through that proxy, and the certificates the Mac's system store trusts are trusted (`jr25_an_extension_uses_the_proxy_and_the_system_certificates`). This holds for every Extension. A proxy set only in a shell's profile or in System Settings is not seen by an App opened from the Finder (policy).

## Moving a ticket and the sprint

**JR10 a card moves by the right-click menu, not a status button.** The owner, asked how a card moves (status button or right-click): "right click and drag and drop slick performant one". Given a card, then it has no status button and `S` is not bound; the ticket moves through the menu's `Move to ▸` (JR11), and choosing a status moves the ticket over REST and shows the card in its new column on the next read (`jr10_choosing_a_status_moves_the_ticket`). A failed move leaves the card where it was and shows `failed` (JR1) in the panel's one line (`jr10_a_failed_move_leaves_the_card`).

**JR11 Move to is the same list in the right-click menu.** Given the menu of a card or backlog row, when `Move to ▸` opens, then it holds the board's statuses, and a click moves the ticket (`jr11_move_to_lists_the_allowed_statuses`, `jr11_move_to_moves_the_ticket`). `Move to ▸` lists the board's statuses and reads no transitions; they are read only when a move is chosen, for that ticket only (`jr11_move_to_reads_no_transitions_until_the_move`). A move no transition allows fails with a line naming the statuses the ticket can move to (`jr11_a_move_with_no_transition_names_the_options`).

**JR12 ticked backlog rows are added to the active sprint.** Given ticked rows, when `Add to sprint` is pressed, or chosen on one row's menu, then one REST call adds the keys to the active sprint and the rows move to the board on the next read (`jr12_ticked_rows_join_the_sprint`, `jr12_the_menu_adds_one_row`). `Add to sprint` is absent from a board card's menu (`jr12_a_board_card_has_no_add_to_sprint`), and so is it with no active sprint (`jr12_no_active_sprint_offers_no_add_to_sprint`).

**JR13 a ticket's right-click menu holds five entries.** Given a card or backlog row, when it is right-clicked or `M` is pressed, then the menu (EP31) holds, in order: `Start an Agent to deliver`, `Send to an Agent ▸` (this Project's live Agents, each with its state), `Move to ▸` (JR11), `Add to sprint` (backlog rows only) and `Open in Jira`; Enter on the selected item starts an Agent (`jr13_the_menu_holds_the_five_entries_in_order`, `jr13_send_to_lists_this_projects_live_agents_with_state`, `jr13_enter_starts_an_agent`). `Open in Jira` opens the ticket's URL and sends no write to Jira (`jr13_open_in_jira_writes_nothing`).

## Handing a ticket to an Agent

**JR14 Start opens an editable sheet first.** Given `Start an Agent to deliver`, when chosen, then a confirm sheet (EP32) opens filled with the name `<KEY> <first words>`, the branch `<key>-<slug>` and a first prompt that names the ticket and its link, and nothing starts until ⌘↵ sends; Esc cancels and starts nothing (`jr14_the_start_sheet_is_filled`, `jr14_nothing_starts_until_send`). On send, the Agent starts with the edited name, branch and prompt, placed under the Mode (EP13), linked to the ticket (JR8; `jr14_send_starts_the_agent_with_the_edited_values`).

**JR15 Send opens an editable sheet first.** Given `Send to an Agent ▸` on a live Agent, when chosen, then a confirm sheet opens filled with the Agent, its branch and the message about the ticket, and nothing is sent until ⌘↵; Esc cancels (`jr15_the_send_sheet_is_filled`, `jr15_nothing_is_sent_until_send`). On send, the message reaches that Agent, which is linked to the ticket (`jr15_send_delivers_the_edited_message`). Sending (JR14 or JR15) moves a ticket in To do to In progress over REST, and leaves any other status as it is (`jr15_sending_moves_todo_to_in_progress`, `jr15_sending_leaves_other_statuses`).

## Asking Agents to pull, and the Agent's own commands

**JR16 the backlog opens a sheet that starts an Agent to pick tickets.** Given the backlog, when `Ask an Agent to pull` is pressed, then a confirm sheet opens filled with a first prompt naming the sprint's points and the backlog's keys, and nothing starts until ⌘↵ (`jr16_the_pull_sheet_names_the_sprints_points`, `jr16_nothing_starts_until_send`). The Agent that starts has the sheet's edited prompt and is placed under the Mode (EP13).

**JR17 the pulling Agent asks the owner once before it adds any.** Given a pulling Agent, when it has chosen tickets, then it raises one Todo question naming them and their points, and adds none to the sprint until the owner answers yes (`jr17_the_agent_asks_one_todo_question_before_adding`, `jr17_no_ticket_joins_the_sprint_before_the_answer`). This Todo is the Agent's, never a Jira ticket as a Todo (see Regression).

**JR18 `rup jira view|move|comment` read and move the Agent's ticket.** Given the manifest `commands` `view`, `move` and `comment`, when an Agent runs `rup jira view <key>`, then it prints the ticket's key, status, summary and description from Jira; `rup jira move <key> <status>` moves it; `rup jira comment <key> <text>` adds the comment (`jr18_view_prints_the_ticket`, `jr18_move_moves_the_ticket`, `jr18_comment_adds_the_comment`). Each fails with exit 1 and one stderr line for each failure of JR1 (`jr18_each_command_names_a_jira_failure`).

**JR19 a ticket moves to In review when its Agent's PR checks pass.** Given a ticket linked to an Agent (JR8) whose Pull Request's checks pass, when the Extension sees it, then it moves the ticket to the In review status once, and a ticket not in To do or In progress is left (`jr19_passing_checks_move_the_ticket_to_review`, `jr19_it_moves_once`, `jr19_a_done_ticket_is_left`).

**JR20 the Jira panel sits only in its Mode and the Todos list is unchanged.** Given the panel, a read and any action, then no alert, Toast, badge, count, Inbox row or selection move happens outside the Mode (`jr20_nothing_is_raised_outside_the_mode`); and no read creates a Todo, so the Todos list is the same before and after (`jr20_no_ticket_becomes_a_todo`).

**JR21 menu, sheet and peek are overlays.** Given a card, when its menu, sheet or Space peek opens or closes, then no other element of the panel changes in its Panel data, and the App draws them over the board (EP30–EP32; `jr21_overlays_change_no_panel_element`). Their pixel behavior is the design critic's (policy).

**JR26 dropping a card on another column moves the ticket.** Work order: [#11678](https://github.com/saadshahd/roundup/issues/11678). Given the board's `columns` element, then it names a drop action (EP33, U8087) (`jr26_the_board_names_a_drop_action`). Given a drop of a card on a column, then the Extension moves the ticket through the same call as the menu's `Move to ▸` (JR11), to a status in the target column (the status Jira's transitions allow in that column's category, the first such by Jira's order), once (`jr26_a_drop_moves_the_ticket_once`). The card stays in the target column while the call runs; when the call fails, or Jira allows no status in that column, the next render holds the card in its old column and the panel's one line says `failed` (JR1) naming the statuses the ticket can move to (`jr26_a_failed_drop_returns_the_card_and_says_failed`, `jr26_a_drop_no_transition_allows_names_the_options`). A drop on the card's own column sends no call (`jr26_a_drop_on_the_own_column_sends_nothing`). Drawing the board, starting a drag and hovering a column read no transitions, for any ticket; only a drop, or choosing a status in `Move to ▸` (JR11), reads them (`jr26_no_read_of_transitions_before_the_drop`). The right-click menu and `M` move a ticket as before (JR10, JR11, JR13). Not wanted: reordering inside a column; dragging a backlog row into the sprint.

## In the App

**JR27 selecting the Jira Mode shows its panel.** Work order: [#12021](https://github.com/saadshahd/roundup/issues/12021). Bug: in `Roundup.app 0.1.0-alpha.36770` with the settings and capabilities set, the Mode showed "This Extension has not shown a panel yet" for good, since nothing ran `jira.selected` and the action declared no `selected` argument. Given an Extension that declares the action `<name>.selected`, when the owner selects its Mode, then the App runs it with `{selected: true}`, and with `{selected: false}` when the owner leaves the Mode, once each per change (`jr27_selecting_the_mode_runs_selected_true`, `jr27_leaving_the_mode_runs_selected_false`); an Extension that declares none gets no call (`jr27_no_selected_action_no_call`). Given the action `jira.selected`, then it declares the boolean argument `selected`, so `rup do jira.selected selected=true` runs and a call without it is refused naming it (`jr27_selected_declares_its_boolean_argument`). Given the settings JR1 needs, when the Mode is selected the first time, then the panel shows the board (JR3) within one read, and with a setting missing it shows JR2's one row, never the "not shown yet" line (`jr27_the_first_selection_shows_a_panel`). A test against the bundled `extensions/jira` drives the path from the Mode's selection, not a direct call of `board.select`.

**JR22 the App ships Jira, off until turned on.** Given the App's bundle, when a Project that never turned `jira` on loads it, then `extension.list` shows it `bundled` and off, it has no Mode, and `extension.capabilities` gives it a switch, so no alert asks. When the switch is turned on, that Project has the Mode and nothing waits for approval; other Projects stay off. This holds for every Extension that ships with roundup, whether or not it declares settings (amends HU9, HU10). Test: `jr22_bundled_jira_is_off_until_turned_on` in `crates/rupd/tests`; `just app-bundle-check` proves the bundle holds it.

## Regression

- The Todos list does not change: no Jira ticket becomes a Todo (JR20).
- The panel raises no alert, Toast, badge or count outside its Mode (P16, EP10).
- The existing Extensions and the components of EP30–EP32 are unchanged.

## Open

The writes are read from Atlassian's documentation and not run on a real site: a move is `POST /rest/api/3/issue/<key>/transitions` with `{transition: {id}}`, after `GET` of the same path lists the transitions; adding to a sprint is `POST /rest/agile/1.0/sprint/<id>/issue` with `{issues: [key]}`. The owner's first move and first add are the check.
