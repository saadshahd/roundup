import { isDoor } from "../state/doorNode";
import { captureActions } from "./registry";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import { saveAppSettings } from "../settings/preferences";
import { createFakeApp } from "../testing/fakeApp";
import { mountNavigation as mount } from "../testing/navigationFixture";
import { agent, info } from "../testing/nodes";
import { openProjectPage, projectMenu } from "../testing/menuProbe";
import { storageIdle } from "../state/storage";

// Connected App seam: acknowledged calls, selection, focus and disposal. Appearance belongs to U26.
// A save queued as the test ends lands after a clear that does not wait for it, and the next test starts with it.
afterEach(async () => { cleanup(); await storageIdle(); localStorage.clear(); });

const key = (code: string, options: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { code, key: code === "Enter" ? "Enter" : code.replace("Key", "").toLowerCase(), bubbles: true, cancelable: true, ...options });
  (document.activeElement ?? document.body).dispatchEvent(event);
  flush();

  return event.defaultPrevented;
};

const leader = (code: string) => { key("KeyK", { metaKey: true }); key(code); };



it("u2539b_capture_keeps_requested_work_items_unmounted_until_filing", async () => {
  await mount();
  key("KeyT", { metaKey: true, altKey: true });
  const field = await screen.findByRole("textbox", { name: "Capture a Todo" });
  await waitFor(() => expect(document.activeElement).toBe(field));
  expect(document.querySelector(".todos-tab, .shelf-tabs")).toBeNull();
});

it("u2539b_other_project_attention_opens_its_requesting_terminal", async () => {
  const { app } = await mount();
  const other = app.of("/project0");
  other.handlers["rail.tree"] = () => [agent("other", "needs-you", "ready")];
  other.handlers["terminal.list"] = () => [info("t-other", { owner: "other" })];
  other.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" });
  const tab = await screen.findByRole("tab", { name: /project0/ });
  await waitFor(() => expect(tab.querySelector('.tab-mark[data-kind="needs-you"]')).not.toBeNull());
  const attention = tab.querySelector(".tab-mark")!;
  fireEvent.click(attention);
  await waitFor(() => expect(document.querySelector('.pane-screen [data-terminal="t-other"]')).not.toBeNull());
});

it.each(["resources"])("u2539b_landing_opens_requested_surfaces_and_returns: %s", async view => {
  const { connected } = await mount();

  if (view === "resources") {
    connected().rail.select("a0");
    flush();
  }

  openProjectPage(`view:${view}`, "/p");
  await waitFor(() => expect(connected().view()).toBe(view));
  openProjectPage(`view:${view}`, "/p");
  await waitFor(() => expect(connected().view()).toBeNull());
});

it.each(["ask", "agent", "terminal", "todo", "items", "inbox", "assign", "project", "changes"].flatMap(task =>
  (task === "assign" ? ["keyboard"] : ["agent", "terminal", "todo", "project", "changes"].includes(task) ? ["keyboard", "native-menu", "terminal"] : ["keyboard", "terminal"]).map(source => ({ task, source, scenario: source === "native-menu" ? "u4278b_native_accelerator_runs_the_action_once" : "u2539b_top_ten_tasks_complete_within_three_presses" }))))("$scenario: $task from $source", async ({ task, source }) => {
  const { daemon, connected, store, nodes, shells, emulators } = await mount(false, task === "project" ? 7 : 0, task === "assign" ? 12 : 3);
  let presses = 0;
  const press = (code: string, options: KeyboardEventInit = {}) => { presses++; key(code, options); };

  const command = (id: string, code: string, options: KeyboardEventInit = {}) => {
    if (source === "native-menu") { presses++; openProjectPage(id, "/p"); }
    else press(code, options);
  };

  if (source === "terminal") {
    connected().rail.select("a1");
    await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("t-a1"));
  }

  const runLeader = (code: string) => {
    if (source === "native-menu") { presses++; openProjectPage(`action:leader:${code.replace("Key", "")}`, "/p"); }
    else { press("KeyK", { metaKey: true }); press(code); }
  };

  if (task === "ask") {
    daemon.handlers["ask.send"] = params => ({ id: "ask", text: params.text, at: 0n, parts: [] });
    command("action:chord:⌘/", "Slash", { metaKey: true });
    fireEvent.input(await screen.findByLabelText("Ask", { selector: '[role="textbox"]' }), { target: { value: "Do this" } });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Ask", { selector: '[role="textbox"]' })));
    press("Enter");
    await waitFor(() => expect(daemon.calls.filter(call => call.method === "ask.send")).toHaveLength(1));
  } else if (task === "agent") {
    daemon.handlers["agent.spawn"] = () => { const node = agent("new", "idle", "ready"); nodes.push(node); daemon.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" });

 return node; };

    command("action:chord:⌘N", "KeyN", { metaKey: true });
    await waitFor(() => expect(connected().rail.selected()).toBe("new"));
    expect(daemon.calls.filter(call => call.method === "agent.spawn")).toHaveLength(1);
  } else if (task === "terminal") {
    connected().rail.select("home");
    flush();
    daemon.handlers["terminal.open"] = () => { shells.push(info("shell", { owner: "home" }));

 return { terminal_id: "shell" }; };

    command("action:chord:⌘T", "KeyT", { metaKey: true });
    await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));
    expect(emulators.made.has("shell")).toBe(true);
  } else if (task === "todo") {
    command("action:chord:⌥⌘T", "KeyT", { metaKey: true, altKey: true });
    const field = await screen.findByRole("textbox", { name: "Capture a Todo" });
    fireEvent.input(field, { target: { value: "Capture me" } });
    flush();
    press("Enter");
    await waitFor(() => expect(store.todos.some(row => row.title === "Capture me")).toBe(true));
  } else if (task === "items") {
    runLeader("KeyB");
    await screen.findByRole("region", { name: "Todos" });
    expect(document.querySelector(".todos-tab")).not.toBeNull();
  } else if (task === "inbox") {
    runLeader("KeyI");
    await screen.findByRole("region", { name: "Needs you" });
    expect(document.querySelector(".inbox")).not.toBeNull();
  } else if (task === "assign") {
    leader("KeyB");
    const todos = within(await screen.findByRole("region", { name: "Todos" }));
    fireEvent.click(await todos.findByRole("treeitem", { name: /Unassigned/ }));
    const row = await todos.findByRole("button", { name: /^(?:Idle|Blocked|Done) #\d+ Selected work/ });
    fireEvent.click(row);
    flush();
    document.querySelector<HTMLElement>(".rail-row")!.focus();
    runLeader("KeyA");
    const field = await screen.findByRole("combobox");
    fireEvent.input(field, { target: { value: "Agent 11" } });
    await waitFor(() => expect(document.activeElement).toBe(field));
    await waitFor(() => expect(field.getAttribute("aria-activedescendant")).toBe(screen.getByRole("option", { name: "Agent 11" }).id));
    press("Enter");
    await waitFor(() => expect(daemon.calls.filter(call => call.method === "todo.assign").map(call => call.params)).toEqual([{ id: 1, owner: { kind: "agent", id: "a11", parent: null } }]));
  } else if (task === "project") {
    connected().rail.select("a1");
    flush();
    runLeader("KeyP");
    const field = await screen.findByRole("combobox");
    fireEvent.input(field, { target: { value: "project6" } });
    await waitFor(() => expect(document.activeElement).toBe(field));
    press("Enter");
    await waitFor(() => expect(projectMenu.path).toBe("/project6"));
  } else {
    daemon.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", files: [{ path: "a.ts", status: "modified", line: 1, counts: null, blob: null }] }] });
    connected().rail.select("a1");
    void connected().owned.refresh("a1");
    await waitFor(() => expect(captureActions(document.body).some(each => each.value === "action:leader:C")).toBe(true));
    runLeader("KeyC");
    await screen.findByRole("region", { name: "Changes" });
  }

  expect(presses).toBeLessThanOrEqual(3);
});

it("u5919b_menu_tracks_configured_capture_shortcut", async () => {
  const { daemon } = await mount();
  await saveAppSettings({ quickAdd: "ctrl+shift+KeyY" });
  await waitFor(() => expect(projectMenu.items.filter(item => item.group === "create" && item.label === "Capture a Todo").map(item => [item.id, item.shortcut])).toEqual([["action:chord:⌃⇧Y", "⌃⇧Y"]]));
  expect(key("KeyT", { metaKey: true, altKey: true })).toBe(false);
  openProjectPage("action:chord:⌃⇧Y", "/p");
  await screen.findByRole("textbox", { name: "Capture a Todo" });
  key("Escape");
  expect(daemon.calls.filter(call => call.method === "terminal.write")).toHaveLength(0);
});

it("u2539b_empty_project_can_submit_an_ask", async () => {
  const { daemon } = await mount(true);
  daemon.handlers["ask.send"] = params => ({ id: "first", text: params.text, at: 0n, parts: [] });
  expect(daemon.calls.filter(call => call.method === "agent.spawn" || call.method === "ask.send")).toHaveLength(0);
  key("Slash", { metaKey: true });
  const field = await screen.findByLabelText("Ask", { selector: '[role="textbox"]' });
  field.focus();
  fireEvent.input(field, { target: { value: "First work" } });
  flush();
  key("Enter");
  await waitFor(() => expect(daemon.calls.filter(call => call.method === "ask.send").map(call => call.params)).toEqual([expect.objectContaining({ text: "First work" })]));
});

it("u2539b_strip_items_follow_actionable_facts", async () => {
  const { connected, emulators, daemon } = await mount();
  connected().rail.select("a1");
  await waitFor(() => expect(emulators.made.has("t-a1")).toBe(true));
  const terminal = emulators.made.get("t-a1");
  const portal = document.querySelector(".resource-agent");
  expect(document.querySelector(".resource-strip .resource-value")).toBeNull();
  openProjectPage("view:resources", "/p");
  await screen.findByRole("region", { name: "Resources" });
  openProjectPage("view:resources", "/p");
  await screen.findByRole("group", { name: "Terminals" });
  expect(document.querySelector(".resource-agent")).toBe(portal);
  expect(emulators.made.get("t-a1")).toBe(terminal);
  expect(terminal?.disposed).toBe(false);
  expect(daemon.calls.filter(call => call.method === "terminal.write")).toHaveLength(0);
});

it("u2539b_hiding_optional_views_preserves_original_drafts", async () => {
  const { connected, daemon } = await mount();
  const text = "  unfinished\nexact work 🐈  ";
  key("Slash", { metaKey: true });
  const typing = await screen.findByLabelText("Ask", { selector: '[role="textbox"]' });
  fireEvent.input(typing, { target: { value: text } });
  flush();
  fireEvent.keyDown(typing, { key: "Escape", code: "Escape" });
  flush();
  const original = connected().drafts.list().find(draft => draft.destination.surface === "ask")!;
  openProjectPage("view:made", "/p");
  flush();
  openProjectPage("view:made", "/p");
  flush();
  connected().rail.select("a1");
  flush();
  connected().rail.select(null);
  flush();
  key("Slash", { metaKey: true });
  const restored = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Ask" });
  expect(restored.value).toBe(text);
  expect(connected().drafts.list().find(draft => draft.revision === original.revision)?.destination).toEqual(original.destination);
  expect(daemon.calls.filter(call => call.method === "ask.send")).toHaveLength(0);
});

it.each(["working", "idle", "blocked", "needs-you", "error", "done"] as const)("u2539b_each_status_has_at_most_three_resting_presentations: %s", async kind => {
  const { connected, daemon, nodes } = await mount();
  const target = nodes.find(node => node.id === "a0")!;
  daemon.emit({ actor: { kind: "user", id: "you", parent: null }, name: "agent.status", data: { id: target.id, attempt: "1", status_revision: "2", status: { kind, label: "current fact", since: 1, finished: "0" } } });

  const places = () => {
    const found: string[] = [];

    // Each owner counts once: its label and glyph are one presentation. Aggregates
    // are separate owners and count even when they display only a number.
    if (document.querySelector('.rail-row[data-id="a0"]')) found.push("Agent row");

    if (connected().rail.collapsed().has("home") && document.querySelector('.rail-row[data-id="home"]')) found.push("collapsed ancestor");

    if ([...document.querySelectorAll(".inbox-item")].some(row => row.textContent?.includes(target.name))) {
      found.push("Inbox entry", "Inbox section count");
    }

    return found;
  };

  await waitFor(() => expect(connected().rail.nodes.filter(isDoor).find(node => node.id === target.id)?.status?.kind).toBe(kind));
  expect(places().length).toBeLessThanOrEqual(3);
  await waitFor(() => expect(document.querySelector(".rail-tree")).not.toBeNull());
  expect(places().length).toBeLessThanOrEqual(3);
  connected().rail.toggleCollapsed("home");
  flush();
  expect(places().length).toBeLessThanOrEqual(3);
  connected().rail.select("a0");
  flush();
  expect(places().length).toBeLessThanOrEqual(3);
  leader("KeyI");
  await screen.findByRole("region", { name: "Needs you" });
  expect(places().length).toBeLessThanOrEqual(3);
});


it("u4278a_unavailable_actions_are_hidden_or_explain_on_use", async () => {
  const { daemon } = await mount(true);
  await waitFor(() => expect(projectMenu.items.some(item => ["action:leader:C", "action:leader:A", "action:leader:J", "view:resources"].includes(item.id) && item.enabled)).toBe(false));
  expect(projectMenu.items.find(item => item.id === "action:leader:C")?.enabled).toBe(false);
  openProjectPage("action:leader:C", "/p");
  openProjectPage("action:leader:A", "/p");
  openProjectPage("action:leader:J", "/p");
  flush();
  expect(daemon.calls.filter(call => ["agent.changedFiles", "todo.assign", "terminal.write"].includes(call.method))).toHaveLength(0);
});


it("u4278a_no_selected_project_projects_no_actions", async () => {
  const app = createFakeApp();
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} />);
  await waitFor(() => expect(projectMenu.path).toBeNull());
  expect(projectMenu.items.filter(item => item.enabled)).toEqual([]);
  openProjectPage("action:chord:⌘N", "/p");
  flush();
  expect(app.calls.filter(call => call.method === "agent.spawn")).toHaveLength(0);
});

it("u5740a_remaining_navigation_preserves_ask_and_terminal", async () => {
  const { connected, daemon, emulators } = await mount(false, 0, 10);
  const text = "keep exact\n unfinished 🧭  ";
  key("Slash", { metaKey: true });
  const typing = await screen.findByRole("textbox", { name: "Ask" });
  fireEvent.input(typing, { target: { value: text } });
  flush();
  fireEvent.keyDown(typing, { key: "Escape", code: "Escape" });
  flush();
  connected().rail.select("a1");
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("t-a1"));
  const terminal = emulators.made.get("t-a1")!;
  terminal.select("exact Terminal selection\n second line");
  openProjectPage("view:made", "/p");
  await screen.findByRole("region", { name: "Made" });
  expect(connected().rail.selected()).toBeNull();
  leader("KeyK");
  const search = await screen.findByRole("combobox");
  fireEvent.input(search, { target: { value: "Agent 1" } });
  await waitFor(() => expect(screen.getByRole("option", { name: /Agent 1/ })).toBeTruthy());
  key("Enter");
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("t-a1"));
  expect(connected().rail.selected()).toBe("a1");
  expect(emulators.made.get("t-a1")).toBe(terminal);
  expect(terminal.selection()).toBe("exact Terminal selection\n second line");
  connected().rail.select(null);
  flush();
  const overview = document.querySelector<HTMLElement>(".rail-actions button")!;
  overview.focus();
  key("Slash", { key: "?", shiftKey: true });
  await screen.findByRole("dialog", { name: /Help|Keyboard/ });
  key("Escape");
  await waitFor(() => expect(document.activeElement).toBe(overview));
  key("Slash", { metaKey: true });
  expect((await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Ask" })).value).toBe(text);
  expect(terminal.selection()).toBe("exact Terminal selection\n second line");
  expect(daemon.calls.filter(call => !["terminal.resize", "terminal.snapshot", "rail.tree", "terminal.list", "deliverable.list", "ask.list", "ask.guess", "todo.unread", "pad.list", "daemon.ping", "terminal.scheme", "agent.changedFiles", "agent.worktreeState", "todo.list", "workstream.queue", "action.userList", "extension.capabilities", "message.list", "message.reconcileWork", "todo.listHanded", "config.read", "machine.list", "agent.ownedChanges", "agent.links", "agent.linksHeader", "agent.made", "search.find", "agent.printedCommands", "phone.looking", "phone.hidden", "board.readPresence", "guard.refused"].includes(call.method))).toEqual([]);
});

it("u4274b_project_menu_omits_navigation_toggles", async () => {
  await mount();
  expect(projectMenu.items.some(item => ["view:workstreams", "view:terminal-tabs"].includes(item.id))).toBe(false);
  expect(projectMenu.items.find(item => item.id === "action:chord:⌘T")?.enabled).toBe(true);
});
