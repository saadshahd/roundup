import "../pads/PadRichEditor";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { flush } from "solid-js";
import { App } from "../App";
import type { ConnectedProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { storageIdle } from "../state/storage";
import { agent, door, info, workstream } from "../testing/nodes";
import { padHandlers, todoHandlers } from "../testing/stores";
import { editShown } from "../pads/padsFixture";
import { todo } from "../todos/testHarness";
import { fakeEmulators } from "../terminal/paneHarness";
import { showPadsSearch, showShelfTab } from "../testing/shelfTabs";
import { appSettings } from "../settings/preferences";
import { endLeader } from "../keys/registry";
import { openAsk } from "../ask/askFixture";

// A save queued as the test ends lands after a clear that does not wait for it, and the next test starts with it.
afterEach(async () => { cleanup(); endLeader(); await storageIdle(); localStorage.clear(); sessionStorage.clear(); });

const press = (options: { repeat?: boolean } = {}) => {
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  screen.getByRole("button", { name: /^◉ Next:/ }).dispatchEvent(click);
  flush();
  void options;

  return click;
};

const key = (code: string, options: KeyboardEventInit = {}) => {
  fireEvent.keyDown(document.activeElement!, { key: code.replace("Key", "").toLowerCase(), code, ...options });
  flush();
};

const draft = "  Exact unfinished 🦉\nkeep  ";

const open = async (first = false, nodes = [
  workstream("home"),
  agent("watch", "idle", "ready", { parent: "home" }),
  door("door", "idle", "ready", { parent: "home" }),
  workstream("nested", { parent: "home" }),
  agent("need", "error", "Fix this", { parent: "nested" }),
  agent("next", "needs-you", "Answer", { parent: "home" }),
], other = false) => {
  const app = createFakeApp();

  if (!first) { if (other) app.add("/other"); app.add("/p"); }

  const daemon = first ? app : app.of("/p");
  daemon.handlers["rail.tree"] = () => nodes;
  daemon.handlers["terminal.list"] = () => [info("shell", { owner: "home", title: "shell" }), ...nodes.flatMap(node => node.terminal_id ? [info(node.terminal_id, { owner: node.id })] : [])];
  daemon.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 24, after: 0, data: "" });
  daemon.handlers["terminal.resize"] = () => null;
  daemon.handlers["terminal.write"] = () => null;
  Object.assign(daemon.handlers, todoHandlers({ todos: [todo(1, { title: "Work", home: "home" })] }, () => {}));
  Object.assign(daemon.handlers, padHandlers({ pads: [{ incarnation: "notes-1", name: "notes", text: draft, updated_at: 0, revision: 1, home: "home", creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const }], history: [] }, () => {}));

  if (other) {
    const otherDaemon = app.of("/other");
    const otherNodes = [agent("other-need", "needs-you", "Answer")];
    otherDaemon.handlers["rail.tree"] = () => otherNodes;
    otherDaemon.handlers["terminal.list"] = () => otherNodes.flatMap(node => node.terminal_id ? [info(node.terminal_id, { owner: node.id })] : []);
    otherDaemon.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 24, after: 0, data: "" });
    otherDaemon.handlers["terminal.resize"] = () => null;
    otherDaemon.handlers["terminal.write"] = () => null;
  }

  let connection: ConnectedProject | undefined;
  const emulators = fakeEmulators();
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} prepareIdle={value => { connection = value; value.showView("terminal-tabs"); }} createEmulator={id => {
    const emulator = emulators.factory(id);
    const show = emulator.show;
    emulator.show = (host, focus) => {
      const size = show(host, focus);
      // A leaked key must reach the real Pane onInput -> terminal.write boundary.
      host.firstElementChild!.addEventListener("keydown", () => emulators.made.get(id)!.type(new TextEncoder().encode("\n")));

      return size;
    };

    return emulator;
  }} />);

  if (first) await screen.findByRole("button", { name: "Choose Project…" });
  else await screen.findByLabelText("Rail", { selector: '[role="tree"]' });

  return { app, daemon, connected: () => connection!, emulators };
};

const destination = async (id = "need") => waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe(`t-${id}`));

/** The `notes` Pad's row in the Pads tab; the tab lists no other Pad until its count line opens the search (PA6). */
const notesRow = async () => {
  showShelfTab("Pads");

  await showPadsSearch();

  const section = await screen.findByLabelText("Pads", { selector: "section" });

  return within(section).findByRole("button", { name: "notes" });
};

const shelf = async () => {
  showShelfTab("Todos");

  const group = await waitFor(() => {
    const group = document.querySelector('[data-shelf-group="unassigned"] .shelf-group-control');
    expect(group).not.toBeNull();

 return group!;
  });

  fireEvent.click(group);
};

it.each(["rail", "centre", "shelf", "triage", "pad", "drawer", "watch", "door", "shell"])("nj2_a_click_selects_the_head_from_each_focus_place: %s", async place => {
  const { daemon, connected } = await open();
  connected().rail.select("home");
  flush();
  const nested = document.querySelector<HTMLElement>('.rail-row[data-id="nested"]')!;
  fireEvent.click(within(nested).getByRole("button", { name: "Collapse" }));
  flush();

  let target: HTMLElement;

  if (place === "watch" || place === "door") {
    connected().rail.select(place); await destination(place);
    target = document.activeElement instanceof HTMLElement ? document.activeElement : document.body;
    // Verify the input seam is connected before checking that the shortcut stops it.
    key("KeyX");
    await waitFor(() => expect(daemon.calls.some(call => call.method === "terminal.write")).toBe(true));
    daemon.calls.length = 0;
  } else if (place === "shell") {
    fireEvent.click(await screen.findByRole("button", { name: "shell" }));
    target = await waitFor(() => { const screen = document.querySelector<HTMLElement>('[data-terminal="shell"]'); expect(screen).not.toBeNull();

 return screen!; });
  } else if (["shelf", "triage", "pad", "drawer"].includes(place)) {
    await shelf();

    if (place === "pad") {
      const pad = await notesRow();
      pad.focus();
      fireEvent.keyDown(pad, { key: "Enter", code: "Enter" });
      await editShown();
      target = await screen.findByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' });
    } else {
      if (place === "triage") fireEvent.click(await screen.findByRole("button", { name: "Triage" }));
      target = await waitFor(() => { const row = document.querySelector<HTMLElement>(".todo-row-button"); expect(row).not.toBeNull();

 return row!; });

      if (place === "drawer") {
        target.focus();
        fireEvent.keyDown(target, { key: "Enter", code: "Enter" });
        target = await waitFor(() => { const input = document.querySelector<HTMLElement>(".drawer[data-open=true] textarea, .drawer[data-open=true] input"); expect(input).not.toBeNull();

 return input!; });
      }
    }
  } else target = document.querySelector<HTMLElement>(place === "rail" ? '.rail-row[data-id="home"]' : ".centre")!;
  target.tabIndex = -1; target.focus();
  expect(document.activeElement).toBe(target);

  press();
  expect(connected().rail.selected()).toBe("need");
  expect(document.querySelector('.rail-row[data-id="need"]')).not.toBeNull();
  await destination();
  expect(daemon.calls.filter(call => call.method === "terminal.write")).toEqual([]);
});

it("nqb2_the_arrows_visit_the_queue_in_order_across_projects", async () => {
  await open(false, undefined, true);
  const active = () => document.activeElement?.getAttribute("data-terminal");
  const arrow = (name: string) => { screen.getByRole("button", { name }).dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true })); flush(); };

  const visited: (string | null | undefined)[] = [];

  press();
  await waitFor(() => expect(active()).toBe("t-need"));
  visited.push(active());

  for (let step = 0; step < 2; step++) {
    const before = active();
    arrow("Next ask");
    await waitFor(() => { expect(active()).toMatch(/^t-(need|next|other-need)$/); expect(active()).not.toBe(before); });
    visited.push(active());
  }

  expect(new Set(visited)).toEqual(new Set(["t-need", "t-next", "t-other-need"]));
  expect(screen.getByRole("button", { name: "Next ask" }).getAttribute("aria-disabled")).toBe("true");

  arrow("Previous ask");
  await waitFor(() => expect(active()).toBe(visited[1]));
});

it.each(["help", "switcher", "capture", "recording"])("nj2_modal_layers_block_the_click: %s", async layer => {
  const { connected, daemon } = await open();
  await openAsk();
  fireEvent.input(screen.getByLabelText("Ask", { selector: '[role="textbox"]' }), { target: { value: draft } });
  flush();
  key("Escape", { key: "Escape" });
  await waitFor(() => expect(document.querySelectorAll('[role="textbox"][aria-label="Ask"]')).toHaveLength(0));
  document.querySelector<HTMLElement>('.rail-row[data-id="home"]')!.focus();
  const saved = appSettings().quickAdd;

  if (layer === "help") key("Slash", { key: "?", shiftKey: true });
  else if (layer === "switcher") { key("KeyK", { metaKey: true }); key("KeyK"); }
  else if (layer === "capture") key("KeyT", { metaKey: true, altKey: true });
  else {
    window.dispatchEvent(new Event("open-app-settings"));
    const settings = within(await screen.findByRole("region", { name: "Settings" }));
    fireEvent.click(settings.getByRole("tab", { name: "Shortcuts" }));
    // A role query computes each name from computed styles, which cost the first Settings render seconds on a loaded runner; the caption's text finds the same button.
    fireEvent.click((await settings.findByText(/^Quick add Todo/)).closest(".settings-field")!.querySelector("button")!);
  }

  if (layer !== "recording") await screen.findByRole("dialog");
  const selection = connected().rail.selected();
  press(); press({ repeat: true });
  expect(connected().rail.selected()).toBe(selection);
  expect(daemon.calls.filter(call => call.method === "terminal.write")).toEqual([]);

  if (layer === "recording") {
    expect(appSettings().quickAdd).toBe(saved);
  }

  key("Escape", { key: "Escape" });

  if (layer === "recording") fireEvent.click(screen.getByRole("button", { name: "← Back" }));
  await openAsk();
  expect(await screen.findByLabelText("Ask", { selector: '[role="textbox"]' })).toHaveProperty("value", draft);
});

it("nj2_a_click_focuses_the_terminal_and_writes_nothing", async () => {
  const { connected, daemon } = await open(false, [workstream("home"), agent("need", "needs-you", "Answer", { parent: "home" })]);

  connected().drafts.edit({ surface: "pads", object: "notes-1", recipient: null }, { originalName: "notes", source: draft, base: "saved", baseRevision: 1 }, null, "ordinary");
  connected().rail.select("home");
  flush();
  const pad = await notesRow();
  pad.focus();
  fireEvent.keyDown(pad, { key: "Enter", code: "Enter" });
  const field = await screen.findByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' });

  const original = structuredClone(connected().drafts.list());
  expect(original.some(record => record.value.text === draft || record.value.source === draft)).toBe(true);
  field.focus();
  press();
  await destination();

  const reopened = await notesRow();
  reopened.focus();
  fireEvent.keyDown(reopened, { key: "Enter", code: "Enter" });
  await screen.findByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' });

  expect(connected().drafts.list()).toEqual(original);
  expect(daemon.calls.filter(call => ["terminal.write", "ask.send", "message.send", "pad.write"].includes(call.method))).toEqual([]);
});

it("nj2_a_click_selects_the_head_switches_project_and_expands_ancestors", async () => {
  const { app, daemon, connected } = await open(false, undefined, true);
  connected().rail.select("home");
  flush();
  const nested = document.querySelector<HTMLElement>('.rail-row[data-id="nested"]')!;
  fireEvent.click(within(nested).getByRole("button", { name: "Collapse" }));
  flush();

  const otherTab = screen.getByRole("tab", { name: /other/ });
  fireEvent.click(otherTab);
  await waitFor(() => expect(otherTab.getAttribute("aria-selected")).toBe("true"));
  daemon.calls.length = 0;

  press();

  await waitFor(() => expect(screen.getByRole("tab", { name: /\bp\b/ }).getAttribute("aria-selected")).toBe("true"));
  expect(document.querySelector('.rail-row[data-id="need"]')?.getAttribute("aria-selected")).toBe("true");
  await destination("need");
  expect(daemon.calls.filter(call => call.method === "terminal.write")).toEqual([]);
  expect(app.of("/other").calls.filter(call => call.method === "terminal.write")).toEqual([]);
});

it("nj2_a_cross_project_arrival_sends_no_extra_resize", async () => {
  const countResizes = (calls: { method: string }[]) => calls.filter(call => call.method === "terminal.resize").length;

  const measureSwitch = async () => {
    const { app, daemon, connected } = await open(false, undefined, true);
    connected().rail.select("need");
    await destination("need");
    const otherTab = screen.getByRole("tab", { name: /other/ });
    fireEvent.click(otherTab);
    await waitFor(() => expect(otherTab.getAttribute("aria-selected")).toBe("true"));
    daemon.calls.length = 0;
    app.of("/other").calls.length = 0;

    fireEvent.click(screen.getByRole("tab", { name: /\bp\b/ }));
    await destination("need");
    const resizes = countResizes(daemon.calls);
    cleanup();
    await storageIdle();
    localStorage.clear();
    sessionStorage.clear();

    return resizes;
  };

  const baseline = await measureSwitch();

  const { app, daemon, connected } = await open(false, undefined, true);
  connected().rail.select("need");
  await destination("need");
  const otherTab = screen.getByRole("tab", { name: /other/ });
  fireEvent.click(otherTab);
  await waitFor(() => expect(otherTab.getAttribute("aria-selected")).toBe("true"));
  daemon.calls.length = 0;
  app.of("/other").calls.length = 0;

  press();
  await destination("need");

  expect(countResizes(daemon.calls)).toBe(baseline);
  expect(countResizes(app.of("/other").calls)).toBe(0);
});


const dockClick = () => { window.dispatchEvent(new Event("dock-reopen")); flush(); };

it("nj3_a_dock_click_on_a_background_app_runs_the_next_action", async () => {
  const { connected } = await open();
  connected().rail.select("home");
  flush();

  dockClick();

  await waitFor(() => expect(document.querySelector('.rail-row[data-id="need"]')?.getAttribute("aria-selected")).toBe("true"));
});

it("nj3_a_dock_click_with_an_empty_queue_changes_no_selection", async () => {
  const { connected } = await open(false, [workstream("home"), agent("watch", "idle", "ready", { parent: "home" })]);
  connected().rail.select("watch");
  flush();

  dockClick();

  expect(connected().rail.selected()).toBe("watch");
});
