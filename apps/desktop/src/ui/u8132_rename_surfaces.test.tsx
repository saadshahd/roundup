import { flush } from "solid-js";
import * as v from "valibot";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { ReducedMotionContext } from "../app/reducedMotion";
import { forkCopy } from "../fork/copy";
import { ForkSheet } from "../fork/ForkSheet";
import { mountBubbles } from "../bubbles/bubblesFixture";
import { openTabs, path } from "../header/stripFixture";
import { AGENT, openPad, openShelf, padOf } from "../pads/padsFixture";
import { mountRail, railCallsTo, settled } from "../rail/railFixture";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door, event } from "../testing/nodes";
import { historyLoaded, mountTodos, todo, todoCallsTo, todoEvent } from "../todos/testHarness";
import { markRenamed, RenameMark, RenameShell } from "./RenameShell";

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); sessionStorage.clear(); });

const fail = (message: string): never => { throw new Error(message); };

type Field = HTMLInputElement | HTMLTextAreaElement;

type Pushed = { push: () => void; named: () => string };

type Opened = {
  field: Field;
  current: string;
  sends: () => number;
  refuse?: () => void;
  awayCancels: boolean;
  emptySends: boolean;
  pushed?: Pushed;
};

const refusal = new RpcError(-32003, "refused");

const todoPush = (app: ReturnType<typeof createFakeApp>): Pushed => ({
  push: () => app.emit(todoEvent("todo.updated", todo(5, { title: "session store", body: "Move the cache." }))),
  named: () => v.parse(v.object({ title: v.string() }), todoCallsTo(app, "todo.update").at(-1)?.params).title,
});

const padPush = (app: ReturnType<typeof createFakeApp>): Pushed => ({
  push: () => app.emit(event({ name: "pad.changed", data: { name: "notes" } })),
  named: () => v.parse(v.object({ newName: v.string() }), app.calls.filter(call => call.method === "pad.rename").at(-1)?.params).newName,
});

const railRow = async (): Promise<Opened> => {
  const mounted = await mountRail([agent("a", "idle", "i")]);
  mounted.app.handlers["rail.rename"] = () => agent("a", "idle", "i", { name: "renamed" });
  fireEvent.dblClick(screen.getByText("a"));

  return { field: await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" }), current: "a", sends: () => railCallsTo(mounted.app, "rail.rename").length,
    refuse: () => { mounted.app.handlers["rail.rename"] = () => { throw refusal; }; }, awayCancels: true, emptySends: false,
    pushed: { push: () => mounted.app.emit(event({ name: "rail.changed" })), named: () => v.parse(v.object({ name: v.string() }), railCallsTo(mounted.app, "rail.rename").at(-1)).name } };
};

const todoRow = async (): Promise<Opened> => {
  const mounted = await mountTodos([todo(5, { title: "session store", body: "Move the cache." })], false);
  // SAFETY: the fixture reply carries only the fields the Drawer reads.
  mounted.app.handlers["todo.getHistory"] = () => ({ changes: [{ seq: 2 }], unread: 0 }) as never;
  mounted.app.handlers["todo.update"] = () => todo(5, { title: "session cache" });
  const row = (await screen.findAllByRole("button", { name: /#5/ })).find(candidate => candidate.className !== "word") ?? fail("no row");
  fireEvent.dblClick(within(row).getByText("session store"));

  return { field: await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" }), current: "session store", sends: () => todoCallsTo(mounted.app, "todo.update").length,
    refuse: () => { mounted.app.handlers["todo.update"] = () => { throw refusal; }; }, awayCancels: true, emptySends: false, pushed: todoPush(mounted.app) };
};

const padRow = async (): Promise<Opened> => {
  const shelf = await openShelf([padOf("notes", AGENT, "a")]);
  fireEvent.dblClick(await screen.findByText("notes", { selector: ".shelf-title" }));

  return { field: await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" }), current: "notes", sends: () => shelf.app.calls.filter(call => call.method === "pad.rename").length,
    refuse: () => { shelf.app.handlers["pad.rename"] = () => { throw refusal; }; }, awayCancels: true, emptySends: false, pushed: padPush(shelf.app) };
};

const padTitle = async (): Promise<Opened> => {
  const shelf = await openShelf([padOf("notes", AGENT, "a")]);
  await openPad("notes");
  fireEvent.dblClick(screen.getByText("notes", { selector: ".pad-head-name" }));
  flush();

  return { field: await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" }), current: "notes", sends: () => shelf.app.calls.filter(call => call.method === "pad.rename").length,
    refuse: () => { shelf.app.handlers["pad.rename"] = () => { throw refusal; }; }, awayCancels: true, emptySends: false, pushed: padPush(shelf.app) };
};

const projectTab = async (): Promise<Opened> => {
  const { app } = await openTabs({ api: [], web: [] });
  const original = app.renameProject.bind(app);
  let sent = 0;
  let named = "";
  app.renameProject = async (...args) => { sent += 1;
    named = args[1];

 return original(...args); };

  await settled();
  const target = await within(await screen.findByRole("tablist", { name: "Projects" })).findByRole("tab", { name: /^api/ });
  fireEvent.dblClick(target.querySelector(".tab-name") ?? fail("no tab name"));

  return { field: await screen.findByLabelText<HTMLInputElement>("Project name", { selector: "input" }), current: "api", sends: () => sent,
    refuse: () => { app.renameProject = async () => { throw refusal; }; }, awayCancels: false, emptySends: true,
    pushed: { push: () => app.exitDaemon({ code: null }, path("web")), named: () => named } };
};

const terminalTab = async (): Promise<Opened> => {
  await mountBubbles();
  const writes = vi.spyOn(Storage.prototype, "setItem");
  flush();
  fireEvent.dblClick(document.querySelector('button.terminal-tab[data-bubble="2"]') ?? fail("no tab"));
  flush();
  const field = await waitFor(() => document.querySelector<HTMLInputElement>(".terminal-tab-editor input") ?? fail("no field"));

  return { field, current: "zsh", sends: () => writes.mock.calls.filter(([key]) => key === "roundup:bubble-places:/p").length, awayCancels: false, emptySends: false };
};

const drawerTitle = async (): Promise<Opened> => {
  const mounted = await mountTodos([todo(5, { title: "session store", body: "Move the cache." })], false);
  mounted.app.handlers["todo.update"] = () => todo(5, { title: "session cache" });
  const row = (await screen.findAllByRole("button", { name: /#5/ })).find(candidate => candidate.className !== "word") ?? fail("no row");
  row.focus();
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
  const drawer = await screen.findByRole("complementary", { name: "Drawer" });
  await within(drawer).findByRole("region", { name: "Activity" });
  await historyLoaded(mounted.app);
  fireEvent.dblClick(document.querySelector(".todo-detail-title p[tabindex]") ?? fail("no title"));

  return { field: await within(drawer).findByRole<HTMLTextAreaElement>("textbox", { name: "Title" }), current: "session store", sends: () => todoCallsTo(mounted.app, "todo.update").length,
    refuse: () => { mounted.app.handlers["todo.update"] = () => { throw refusal; }; }, awayCancels: false, emptySends: true, pushed: todoPush(mounted.app) };
};

const forkRow = async (): Promise<Opened> => {
  const app = createFakeApp();
  let named = "old";
  const forkRename = vi.fn(async (_path: string, name: string) => { named = name; });
  app.forkRename = forkRename;
  app.forkList = async () => [{ name: named, colour: "teal", path: `/h/forks/${named}`, collides: null }];
  render(() => <ForkSheet app={app} open sources={() => [{ path: "/Users/me/repos/docs", name: "docs", nodes: [door("d1", "working", "Door", { name: "Door", order: 0 })] }]} onClose={() => {}} />);
  const row = within(await screen.findByRole("listitem"));
  fireEvent.click(row.getByRole("button", { name: forkCopy.rename }));

  const field = row.getByLabelText<HTMLInputElement>(forkCopy.renameField("old"));
  await waitFor(() => expect(document.activeElement).toBe(field));

  return { field, current: "old", sends: () => forkRename.mock.calls.length,
    refuse: () => { app.forkRename = async () => { throw new Error("refused"); }; }, awayCancels: true, emptySends: false };
};

const SURFACES: readonly [string, () => Promise<Opened>][] = [
  ["a Rail row", railRow], ["a Todo row", todoRow], ["a Pad row", padRow], ["the open Pad's title", padTitle],
  ["a Project tab", projectTab], ["a Terminal tab", terminalTab], ["the open Todo's title", drawerTitle], ["a Fork row", forkRow],
];

const check = () => document.querySelector<HTMLButtonElement>(".rename-shell:not([data-leaving]) .rename-check[data-shown='true']");

const type = (field: Field, value: string) => { fireEvent.input(field, { target: { value } }); flush(); };

const marked = () => document.querySelector("[data-renamed]");

it.each(SURFACES)("u8132_each_rename_surface_opens_focused_with_its_text_selected (%s)", async (_name, open) => {
  const { field, current } = await open();

  await waitFor(() => {
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, current.length]);
  });
  type(field, "");
  expect(field.placeholder).toBe(current);
});

const CASES = <T extends string>(cases: readonly T[]) => SURFACES.flatMap(([name, open]) => cases.map(which => [name, which, open] as const));

it.each(CASES(["enter", "click"]))("u8132a_the_check_shows_for_a_changed_name_and_a_click_sends_the_one_rename (%s, %s)", async (_name, how, open) => {
  const surface = await open();
  expect(check()).toBeNull();

  for (const same of ["", "   ", surface.current]) {
    type(surface.field, same);
    expect(check()).toBeNull();
  }

  type(surface.field, "renamed");
  await waitFor(() => expect(check()).not.toBeNull());
  const button = check() ?? fail("no check");
  expect([button.tabIndex, button.getAttribute("aria-label")]).toEqual([-1, "Save"]);
  expect(fireEvent.mouseDown(button)).toBe(false);
  expect(fireEvent.pointerDown(button)).toBe(false);

  if (how === "enter") fireEvent.keyDown(surface.field, { key: "Enter" });
  else fireEvent.click(button);
  await waitFor(() => expect(surface.sends()).toBe(1));
});

it.each(CASES(["acknowledged", "refused", "cancelled"]))("u8132b_only_an_acknowledged_user_rename_carries_the_highlight (%s, %s)", async (_name, how, open) => {
  const surface = await open();

  if (how === "refused" && !surface.refuse) return;

  if (how === "refused") surface.refuse?.();
  type(surface.field, "renamed");
  await waitFor(() => expect(check()).not.toBeNull());
  fireEvent.keyDown(surface.field, { key: how === "cancelled" ? "Escape" : "Enter" });

  if (how === "acknowledged") {
    await waitFor(() => expect(marked()).not.toBeNull());
    await new Promise(resolve => setTimeout(resolve, 30));
    cleanup();
    await open();
    expect(marked()).toBeNull();

    return;
  }

  await new Promise(resolve => setTimeout(resolve, 30));
  expect(marked()).toBeNull();
});

it.each(SURFACES)("u8132g_a_push_mid_typing_keeps_the_typed_text_and_enter_sends_it (%s)", async (_name, open) => {
  const surface = await open();

  if (!surface.pushed) return;
  type(surface.field, "ren");
  surface.pushed.push();
  await new Promise(resolve => setTimeout(resolve, 50));
  flush();
  expect([surface.field.isConnected, surface.field.value]).toEqual([true, "ren"]);

  type(surface.field, "renamed");
  fireEvent.keyDown(surface.field, { key: "Enter" });
  await waitFor(() => expect(surface.pushed?.named()).toBe("renamed"));
});

it("u8132b_a_daemon_made_rename_carries_no_highlight", async () => {
  const mounted = await mountRail([agent("a", "idle", "i")]);
  mounted.app.handlers["rail.tree"] = () => [agent("a", "idle", "i", { name: "named by the Daemon" })];
  // SAFETY: the fixture event carries only its name.
  mounted.app.emit({ name: "rail.changed", data: null } as never);
  await screen.findByText("named by the Daemon");
  expect(marked()).toBeNull();
});

it.each(CASES(["escape", "click away", "emptied"]))("u8132c_escape_and_a_click_away_send_nothing_and_show_the_old_name (%s, %s)", async (_name, how, open) => {
  const surface = await open();

  if (how === "click away" && !surface.awayCancels) return;

  if (how === "emptied" && surface.emptySends) return;

  if (how === "emptied") {
    type(surface.field, "   ");
    fireEvent.keyDown(surface.field, { key: "Enter" });
  } else {
    type(surface.field, "renamed");

    if (how === "escape") fireEvent.keyDown(surface.field, { key: "Escape" });
    else fireEvent.blur(surface.field);
  }

  await new Promise(resolve => setTimeout(resolve, 30));
  expect(surface.sends()).toBe(0);
  expect(marked()).toBeNull();
  expect(check()).toBeNull();
  expect(screen.getAllByText(surface.current, { exact: false }).length).toBeGreaterThan(0);
});

it("u8132c_a_closed_frame_fades_out_where_the_field_was", async () => {
  const { field } = await padRow();
  fireEvent.keyDown(field, { key: "Escape" });
  await waitFor(() => expect(document.querySelector(".rename-shell[data-leaving]")).not.toBeNull());
  await waitFor(() => expect(document.querySelector(".rename-shell[data-leaving]")).toBeNull());
});

it("u8132d_a_renamed_pad_starts_one_layout_projection", async () => {
  const shelf = await openShelf([padOf("alpha", AGENT), padOf("notes", AGENT), padOf("omega", AGENT)]);
  shelf.app.handlers["pad.list"] = () => [...shelf.state.pads].sort((a, b) => a.name.localeCompare(b.name)).map(pad => ({ ...pad }));
  const projected: string[] = [];

  const watch = new MutationObserver(records => {
    for (const record of records) {
      if (record.target instanceof Element && record.target.getAttribute("data-layout") === "position") projected.push(record.target.getAttribute("data-incarnation") ?? "");
    }
  });

  watch.observe(document.body, { attributes: true, attributeFilter: ["data-layout"], subtree: true });

  const rename = async (from: string, to: string) => {
    fireEvent.dblClick(await screen.findByText(from, { selector: ".shelf-title" }));
    const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
    await waitFor(() => expect(document.activeElement).toBe(field));
    type(field, to);
    fireEvent.keyDown(field, { key: "Enter" });
    await screen.findByText(to, { selector: ".shelf-title" });
    await new Promise(resolve => setTimeout(resolve, 30));
  };

  await rename("notes", "nova");
  expect(projected).toEqual([]);

  await rename("nova", "zulu");
  expect(new Set(projected).size).toBe(3);
  expect(projected).toHaveLength(3);
  watch.disconnect();
});

it("u8132e_reduced_motion_shows_no_scale_and_no_highlight", async () => {
  const shown = (reduced: boolean) => {
    const view = render(() => <ReducedMotionContext value={() => reduced}><div><RenameShell changed save={() => {}} /><RenameMark object="x" /></div></ReducedMotionContext>);
    markRenamed("x");

    return view;
  };

  const calm = shown(true);
  expect(check()).not.toBeNull();
  await new Promise(resolve => setTimeout(resolve, 10));
  expect(marked()).toBeNull();
  calm.unmount();

  const lively = shown(false);
  await waitFor(() => expect(marked()).not.toBeNull());
  lively.unmount();
});

it("u8132f_two_renames_within_560ms_each_run_their_own_highlight", async () => {
  vi.useFakeTimers();

  try {
    render(() => <div><RenameMark object="one" /><RenameMark object="two" /></div>);
    markRenamed("one");
    flush();
    vi.advanceTimersByTime(300);
    markRenamed("two");
    flush();
    expect(document.querySelectorAll("[data-renamed]")).toHaveLength(2);

    vi.advanceTimersByTime(300);
    const layer = document.querySelector("[data-renamed]");
    markRenamed("one");
    flush();
    expect(document.querySelector("[data-renamed]")).toBe(layer);
    vi.advanceTimersByTime(10);
    cleanup();
    render(() => <RenameMark object="one" />);
    flush();
    expect(marked()).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

it("u8132f_a_frame_detached_with_its_field_still_fades_out", async () => {
  const view = render(() => <div><RenameShell changed save={() => {}} /></div>);
  const shell = document.querySelector(".rename-shell") ?? fail("no shell");
  shell.getBoundingClientRect = () => new DOMRect(10, 10, 100, 20);
  fireEvent.keyDown(document.body, { key: "Escape" });
  document.body.replaceChildren();
  view.unmount();
  expect(document.querySelector(".rename-shell[data-leaving]")).not.toBeNull();
  await waitFor(() => expect(document.querySelector(".rename-shell[data-leaving]")).toBeNull());
});
