import { chooseFooter } from "../rail/railFixture";
import { questionDialog, answerQuestion } from "../shelf/bulkQuestionHarness";
import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { createSignal, flush } from "solid-js";
import fuzzysort from "fuzzysort";
import { CHORDS, CHORD_ROWS, LEADER_ROWS } from "../keys/chords";
import { leaderKey } from "../keys/leaderFixture";
import { openTabs, tab } from "../header/stripFixture";
import { agent, info, workstream } from "../testing/nodes";
import { field, mountSwitcher, openSwitcher, switcherKey as press } from "./switcherFixture";
import { notice } from "../testing/notices";
import { isProvisional } from "../state/rail";

afterEach(() => { vi.restoreAllMocks(); cleanup(); localStorage.clear(); sessionStorage.clear(); });

it.each(["new", " NeW ", "nsh", "Agent with prompt", "zzzz-no-match", "", "   "])(
  "z3788b_queries_rank_both_groups_and_keep_blank_order: %s", async (query) => {
    const destinations = [
      { value: "renew", label: "renew-token" },
      { value: "ws", label: "new" },
      { value: "first", label: "New Agent" },
      { value: "second", label: "New Agent" },
      { value: "terminal:7", label: "new-shell" },
    ];

    await mountSwitcher("ws", [
      workstream("ws", { name: "new" }),
      agent("first", "idle", "idle", { parent: "ws", name: "New Agent" }),
      agent("renew", "error", "failure", { parent: "ws", name: "renew-token", order: 1 }),
      agent("second", "idle", "idle", { parent: "ws", name: "New Agent", order: 2 }),
    ], [info("7", { owner: "ws", title: "new-shell" })]);
    await show();
    const actions = actionRows().map(row => ({ value: row.dataset.value!, label: row.querySelector(".switcher-name")!.textContent! }));

    const ranked = (group: typeof destinations) => {
      if (!query.trim()) return group.map(entry => entry.value);

      return [...fuzzysort.go(query.trim(), group, { key: "label", threshold: 0, limit: 0 })]
        .sort((a, b) => b.score - a.score || group.indexOf(a.obj) - group.indexOf(b.obj))
        .map(result => result.obj.value);
    };

    await search(query);
    await waitFor(() => expect(options().map(row => row.dataset.value)).toEqual([...ranked(destinations), ...ranked(actions)]));
    const groups = within(document.querySelector(".switcher")!).queryAllByRole("group", { name: "Actions" });

    expect(groups.flatMap(group => within(group).getAllByRole("option").map(row => row.getAttribute("data-value")))).toEqual(ranked(actions));
  },
);

const options = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('.switcher [role="option"]')];

const actionRows = (): HTMLElement[] => options().filter((row) => row.dataset.value?.startsWith("action:"));

const actionNames = (): (string | null | undefined)[] => actionRows().map((row) => row.querySelector(".switcher-name")?.textContent);

const search = async (text: string) => {
  fireEvent.input(field()!, { target: { value: text } });
  await waitFor(() => expect(field()!.value).toBe(text));
};

const show = async () => {
  openSwitcher();
  await waitFor(() => expect(field()).not.toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(field()));
};

const chooseAction = async (label: string, how: "enter" | "pointer") => {
  await search(label);
  const option = actionRows().find((row) => row.querySelector(".switcher-name")?.textContent === label)!;
  expect(option).toBeDefined();

  if (how === "pointer") {
    fireEvent.pointerDown(option, { button: 0, pointerType: "mouse" });
    flush();
    fireEvent.pointerUp(option, { button: 0, pointerType: "mouse" });
    flush();
    fireEvent.click(option);
  } else press("Enter", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
};

it.each(["enter", "pointer"] as const)("u2572b_actions_share_key_behavior_in_the_opening_view: creation by %s", async (how) => {
  const { app, connected } = await mountSwitcher("ops");
  const outcomes: unknown[] = [];
  app.handlers["agent.spawn"] = (params) => {
    outcomes.push({ params, closed: field() === null, selected: connected.rail.nodes.some(node => node.id === connected.rail.selected() && isProvisional(node)) });

    return agent("created", "idle", "idle", { terminal_id: "created-terminal" });
  };

  const trees = () => app.calls.filter((call) => call.method === "rail.tree").length;
  const before = trees();

  press("n", { metaKey: true, code: "KeyN" });
  await waitFor(() => expect(outcomes).toHaveLength(1));
  const keyOutcome = outcomes[0];
  // The creation reads the tree once it is answered; `settled` waits for that read.
  await waitFor(() => expect(trees()).toBe(before + 1));
  await connected.rail.settled();
  await show();
  await chooseAction("New Agent", how);
  await waitFor(() => expect(outcomes).toEqual([keyOutcome, keyOutcome]));
  expect(app.calls.filter((call) => call.method === "terminal.write")).toEqual([]);
});

it("u2572b_action_choice_does_not_select_a_highlighted_destination", async () => {
  const { app, connected } = await mountSwitcher("ops");
  app.handlers["agent.spawn"] = () => (agent("created", "idle", "idle", { terminal_id: "created-terminal" }));
  await show();
  await search("Ann");
  press("ArrowDown", {}, field()!);
  expect(connected.rail.selected()).toBe("ops");
  await chooseAction("New Agent", "enter");
  await waitFor(() => expect(app.calls.filter((call) => call.method === "agent.spawn").map((call) => call.params)).toEqual([
    { cwd: "/p", prompt: null, parent: null, model: null, effort: null, cols: 100, rows: 30 },
  ]));
});

it.each([false, true])("u2572b_actions_share_key_behavior_in_the_opening_view: prompted creation %s", async (byAction) => {
  const { app } = await mountSwitcher("ops");
  app.handlers["agent.spawn"] = () => (agent("created", "idle", "idle", { terminal_id: "created-terminal" }));

  if (byAction) { await show(); await chooseAction("Agent with prompt", "enter"); }
  else press("N", { metaKey: true, shiftKey: true, code: "KeyN" });
  await waitFor(() => expect(document.activeElement?.matches(".spawn-prompt-field")).toBe(true));
  const prompt = document.querySelector<HTMLTextAreaElement>(".spawn-prompt-field")!;
  fireEvent.input(prompt, { target: { value: "make this work" } });
  flush();
  press("Enter", {}, prompt);
  await waitFor(() => expect(app.calls.filter((call) => call.method === "agent.spawn").map((call) => call.params)).toEqual([
    { cwd: "/p", prompt: "make this work", parent: null, model: null, effort: null, cols: 100, rows: 30 },
  ]));
});

it.each([false, true])("u2572b_actions_share_key_behavior_in_the_opening_view: rejected Terminal %s", async (byAction) => {
  const { app, connected } = await mountSwitcher("ops", [workstream("ops")], []);
  app.handlers["terminal.open"] = () => { throw new Error("Terminal creation rejected"); };

  if (byAction) { await show(); await chooseAction("New Terminal", "enter"); }
  else press("t", { metaKey: true, code: "KeyT" });
  await waitFor(() => notice("alert"));
  expect(app.calls.filter((call) => call.method === "terminal.open").map((call) => call.params)).toEqual([{ workstream: "ops", cols: 100, rows: 30 }]);
  expect(connected.rail.selected()).toBe("ops");
});

it.each([false, true])("u2572b_actions_share_key_behavior_in_the_opening_view: Ask %s", async (byAction) => {
  await mountSwitcher("ops", [workstream("ops")], []);

  if (byAction) { await show(); await chooseAction("Focus Ask bar", "pointer"); }
  else press("/", { metaKey: true, code: "Slash" });
  await waitFor(() => expect(document.activeElement?.closest(".ask-bar")).not.toBeNull());
});

it.each([false, true])("u2572b_actions_share_key_behavior_in_the_opening_view: Remove cancellation %s", async (byAction) => {
  // AF8717a: an Agent's removal asks nothing; a Workstream with a running Terminal still asks.
  const { app, connected } = await mountSwitcher("ops");
  const row = document.querySelector<HTMLElement>('[data-id="ops"][role="treeitem"]')!;
  row.focus();

  if (byAction) { await show(); await chooseAction("Remove", "enter"); }
  else press("Backspace", { metaKey: true, shiftKey: true }, row);
  await questionDialog();
  await answerQuestion(false);
  expect(app.calls.filter((call) => call.method === "rail.remove")).toEqual([]);
  expect(connected.rail.selected()).toBe("ops");
});

it.each(["M", "W"])("u2572b_actions_share_key_behavior_in_the_opening_view: Bubble %s", async (key) => {
  const results: unknown[] = [];

  for (const byAction of [false, true]) {
    const { app, emulators } = await mountSwitcher("ops");
    await waitFor(() => expect(document.querySelector<HTMLElement>('.bubble[data-bubble="7"]')?.hidden).toBe(false));
    emulators.made.get("7")!.focus();
    await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("7"));

    if (byAction) { await show(); await chooseAction(key === "M" ? "Minimise Bubble" : "Close the Bubble", "enter"); }
    else leaderKey(`Key${key}`, {}, document.activeElement!);

    if (key === "W") {
      await questionDialog();
      await answerQuestion(true);
      await waitFor(() => expect(document.querySelector('.bubble[data-bubble="7"]')).toBeNull());
    } else await waitFor(() => expect(document.querySelector<HTMLElement>('.bubble[data-bubble="7"]')?.hidden).toBe(true));
    results.push(app.calls.filter((call) => call.method === "terminal.close" || call.method === "terminal.write"));
    cleanup();
    sessionStorage.clear();
  }

  expect(results).toEqual(key === "W" ? [[{ method: "terminal.close", params: { id: "7" } }], [{ method: "terminal.close", params: { id: "7" } }]] : [[], []]);
});

it.each(["B", "⇧J"])("u2572b_actions_share_key_behavior_in_the_opening_view: App owner %s", async (key) => {
  for (const byAction of [false, true]) {
    await openTabs({ api: [agent("a", "needs-you", "asks")], web: [agent("w", "error", "failure")] });

    const beforeShelf = document.querySelector<HTMLElement>(".window")?.dataset.shelf;

    if (byAction) { await show(); await chooseAction(key === "B" ? "Resize the Bench" : "Needs you elsewhere", "enter"); }
    else if (key === "B") leaderKey("KeyB");
    else fireEvent.keyDown(document.activeElement ?? document.body, { code: "KeyJ", key: "J", metaKey: true, shiftKey: true });

    // U3721a: `B` steps the Bench from closed to the list, and from the open list to full.
    if (key === "B") await waitFor(() => expect(document.querySelector<HTMLElement>(".window")?.dataset[beforeShelf === "open" ? "shelfMaximised" : "shelf"]).toBe(beforeShelf === "open" ? "true" : "open"));
    else await waitFor(() => expect(tab("api").getAttribute("aria-selected")).toBe("true"));
    cleanup();
  }
});

it.each(["rail", "pane", "bubble", "editor", "text"])("u2572c_actions_follow_opening_context_and_revalidate: %s", async (context) => {
  await mountSwitcher(context === "bubble" || context === "editor" ? "ops" : "ann");
  let focus: HTMLElement;

  if (context === "rail") focus = document.querySelector<HTMLElement>('[data-id="ann"][role="treeitem"]')!;
  else if (context === "pane") focus = document.querySelector<HTMLElement>(".pane-screen [tabindex]")!;
  else if (context === "bubble") focus = document.querySelector<HTMLElement>('.terminal-tab[data-bubble="7"]')!;
  else if (context === "editor") {
    fireEvent.dblClick(document.querySelector('.terminal-tab[data-bubble="7"] .terminal-tab-name')!);
    await waitFor(() => expect(document.querySelector(".terminal-tab-editor input")).not.toBeNull());
    focus = document.querySelector<HTMLInputElement>(".terminal-tab-editor input")!;
  } else {
    focus = document.createElement("input");
    document.body.append(focus);
  }

  focus.focus();
  await show();

  const expected = ["New Agent", "Agent with prompt", "New Workstream", "New Mode", ...(context === "editor" ? [] : ["New Terminal"]),
    "Next needs you", ...(context === "rail" ? ["Rename"] : []), "Remove",
    "Focus Ask bar", ...(context === "pane" ? ["Larger Terminal text", "Smaller Terminal text", "Reset text size", "Find…", "Run printed command"] : []), ...(["bubble", "editor"].includes(context) ? ["Minimise Bubble", "Close the Bubble"] : [])];

  expect(actionNames()).toEqual(expected);
  press("Escape", {}, field()!);

  if (focus.isConnected) await waitFor(() => expect(document.activeElement).toBe(focus));

  if (context === "text") focus.remove();
});

it.each(["daemon", "removed", "selection"])("u2572c_actions_follow_opening_context_and_revalidate: stale %s", async (change) => {
  const [daemonExit, setDaemonExit] = createSignal<{ code: number | null } | null>(null);
  const { app, connected } = await mountSwitcher("ann", undefined, undefined, daemonExit);
  const origin = document.querySelector<HTMLElement>('[data-id="ann"][role="treeitem"]')!;
  origin.focus();
  await show();
  const label = "New Agent";
  await search(label);
  const stale = actionRows().find((row) => row.querySelector(".switcher-name")?.textContent === label)!;
  const before = app.calls.length;

  if (change === "daemon") setDaemonExit({ code: 1 });
  else if (change === "removed") { app.handlers["rail.tree"] = () => []; await connected.rail.refresh(); }
  else connected.rail.select("ops");

  await waitFor(() => expect(actionRows().map(row => row.dataset.value)).not.toContain(stale.dataset.value));
  const afterChange = app.calls.length;
  fireEvent.pointerDown(stale, { button: 0 });
  fireEvent.click(stale);
  flush();
  expect(field()).not.toBeNull();
  expect(app.calls.length).toBe(afterChange);

  if (change !== "selection") expect(connected.rail.selected()).not.toBe("ops");
  expect(app.calls.slice(before).filter((call) => call.method === "terminal.write")).toEqual([]);
});

it("u2572c_no_selection_no_attention_and_a_removed_Bubble_never_fall_back", async () => {
  const { app, connected } = await mountSwitcher(null, [workstream("ws", { name: "only" })], [info("7", { owner: "ws" })]);
  await show();
  expect(actionRows().map(row => row.dataset.value)).toEqual(["action:chord:⌘N", "action:chord:⇧⌘N", "action:chord:⌥⌘N", "action:chord:⇧⌘M", "action:chord:⌘T", "action:chord:⌘/"]);
  press("Escape", {}, field()!);
  connected.rail.select("ws");
  flush();
  document.querySelector<HTMLElement>('.terminal-tab[data-bubble="7"]')!.focus();
  await show();
  expect(actionRows().map(row => row.dataset.value)).toContain("action:leader:W");
  app.handlers["terminal.list"] = () => [];
  await connected.rail.refresh({ terminals: true });
  await waitFor(() => expect(actionRows().map(row => row.dataset.value)).not.toContain("action:leader:W"));
});

it.each(["rail", "bubble", "App"])("u2572d_action_keys_come_from_the_tables: %s", async (context) => {
  if (context === "App") await openTabs({ api: [agent("a", "needs-you", "asks")], web: [agent("w", "error", "failure")] });
  else {
    await mountSwitcher(context === "rail" ? "ann" : "ops");
    document.querySelector<HTMLElement>(context === "rail" ? '[data-id="ann"][role="treeitem"]' : '.terminal-tab[data-bubble="7"]')!.focus();
  }

  await show();

  for (const option of actionRows()) {
    const row = [...CHORD_ROWS, ...LEADER_ROWS].find(row => `action:${"press" in row ? "leader" : "chord"}:${row.keys}` === option.dataset.value)!;
    const keys = "press" in row ? `${CHORDS["leader.open"].keys} ${row.keys}` : row.keys;
    expect([...option.querySelectorAll("kbd.key-chip")].map((chip) => chip.textContent).join("")).toBe(keys.replaceAll(" ", ""));
  }
});

it("u2572_actions_are_captured_at_open", async () => {
  const { app } = await openTabs({ api: [agent("a", "idle", "idle")], web: [agent("w", "idle", "idle")] });
  await show();
  const stale = actionRows()[0]!;
  fireEvent.click(tab("api"));
  await waitFor(() => expect(field()).toBeNull());
  fireEvent.click(stale);
  flush();
  expect(document.querySelector('[data-id="a"][aria-selected="true"]')).toBeNull();
  expect(app.of("/Users/me/web").calls.filter((call) => call.method === "agent.spawn")).toEqual([]);
  expect(app.of("/Users/me/api").calls.filter((call) => call.method === "agent.spawn")).toEqual([]);
});

it("u2572c_an_existing_modal_owns_keys_and_cannot_open_the_Switcher", async () => {
  const { app } = await openTabs({ web: [agent("a", "working", "busy")] });
  press("/", { metaKey: true, code: "Slash" });
  await waitFor(() => expect(document.activeElement?.closest(".ask-bar")).not.toBeNull());
  const menu = document.activeElement!;
  press("k", { metaKey: true, code: "KeyK" }, menu);
  press("k", { code: "KeyK" }, menu);
  expect(field()).toBeNull();
  expect(app.calls.filter((call) => call.method === "agent.spawn" || call.method === "terminal.write")).toEqual([]);
});

it("u2572c_New_Agent_can_return_to_the_existing_prompt_while_creation_is_pending", async () => {
  const { app } = await mountSwitcher("ops");
  press("N", { metaKey: true, shiftKey: true, code: "KeyN" });
  const prompt = document.querySelector<HTMLTextAreaElement>(".spawn-prompt-field")!;
  fireEvent.input(prompt, { target: { value: "keep my draft" } });
  flush();
  app.handlers["rail.createWorkstream"] = () => new Promise(() => {});
  await chooseFooter("Workstream");
  await show();
  expect(actionNames().filter(name => /prompt/i.test(name ?? ""))).toEqual([]);
  await chooseAction("New Agent", "enter");
  expect(document.activeElement).toBe(prompt);
  expect(prompt.value).toBe("keep my draft");
  expect(app.calls.filter((call) => call.method === "agent.spawn")).toEqual([]);
});

it("u2572b_the_Shelf_action_keeps_its_opening_toggle_after_the_overlay_closes", async () => {
  // The Layout measures an overlay: a 1000 px window leaves less than the centre needs beside the Rail and Shelf.
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1000);
  const style = getComputedStyle;

  vi.spyOn(globalThis, "getComputedStyle").mockImplementation(element => {
    const computed = style(element);
    vi.spyOn(computed, "getPropertyValue").mockImplementation(name => ({ "--rail-width": "300px", "--shelf-span": "500px", "--centre-min-width": "388px" })[name] ?? "");

    return computed;
  });
  await openTabs({ web: [agent("w", "idle", "idle")] });
  const window = document.querySelector<HTMLElement>(".window")!;
  press("k", { metaKey: true, code: "KeyK" });
  press("b", { code: "KeyB" });
  await waitFor(() => expect(window.dataset.shelf).toBe("open"));
  await waitFor(() => expect(window.dataset.shelfMode).toBe("overlay"));
  await show();
  expect(window.dataset.shelf).toBe("closed");
  await chooseAction("Resize the Bench", "enter");
  expect(window.dataset.shelf).toBe("closed");
});

it("u2572c_a_root_Terminal_action_does_not_fall_back_to_another_Workstream", async () => {
  const first = workstream("first", { order: 0 });
  const second = workstream("second", { order: 1 });
  const { app, connected } = await mountSwitcher(null, [first, second], []);
  await show();
  expect(actionNames()).toContain("New Terminal");
  await search("New Terminal");
  const stale = actionRows()[0]!;
  app.handlers["rail.tree"] = () => [second];
  await connected.rail.refresh();
  await waitFor(() => expect(actionNames()).not.toContain("New Terminal"));
  fireEvent.click(stale);
  flush();
  expect(field()).not.toBeNull();
  expect(app.calls.filter((call) => call.method === "terminal.open")).toEqual([]);
  expect(connected.rail.selected()).toBeNull();
});

it("u2572c_a_pending_Bubble_owner_removes_its_actions_while_the_Switcher_is_open", async () => {
  const { app } = await mountSwitcher("ops");
  document.querySelector<HTMLElement>('.terminal-tab[data-bubble="7"]')!.focus();
  await show();
  expect(actionNames()).toContain("Close the Bubble");
  app.handlers["terminal.close"] = () => new Promise(() => {});
  fireEvent.click(document.querySelector<HTMLButtonElement>('.terminal-tab-pair[data-bubble="7"] button[aria-label^="Close "]')!);
  await answerQuestion(true);
  await waitFor(() => expect(actionNames()).not.toContain("Close the Bubble"));
  await waitFor(() => expect(app.calls.filter((call) => call.method === "terminal.close").map((call) => call.params)).toEqual([{ id: "7" }]));
  expect(field()).not.toBeNull();
});
