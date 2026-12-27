import { copy } from "../copy";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mountTodos, todo } from "../../todos/testHarness";
import { RpcError } from "../../app/seam";
import { agent, door, event, workstream, USER, info } from "../../testing/nodes";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";

import { openShelf, padOf } from "../../pads/padsFixture";
import { mountBubbles } from "../../bubbles/bubblesFixture";
import { mountAskBar } from "../../ask/askFixture";
import { mountApp, rpcCalls, select } from "../../testing/appFixture";
import { openTabs, tab } from "../../header/stripFixture";
import { openLane } from "../../todos/laneBrowser";

afterEach(cleanup);

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });

const entry = (app: { shownMenus: { items: { label: string; enabled: boolean; children?: { id: string; label: string; enabled: boolean; checked?: boolean }[] }[] }[] }, label: string) =>
  app.shownMenus.at(-1)!.items.find((item) => item.label === label)!;

describe("u2694 the Rail's system menu", () => {
  it("u2694b_the_menu_shows_rename_and_remove_shortcuts", async () => {
    const { app } = await mountRail([door("w", "idle", "idle"), agent("a", "working", "busy")]);

    open("w");
    expect(entry(app, copy.rename)).toMatchObject({ shortcut: "F2" });
    expect(entry(app, copy.remove)).toMatchObject({ shortcut: "⇧⌘⌫" });
  });

  it("u2694b_stopping_a_door_calls_agent_stop", async () => {
    const { app } = await mountRail([door("w", "idle", "ready")]);
    app.handlers["agent.stop"] = () => ({});

    open("w");
    await app.pickMenu(copy.stop);

    expect(railCallsTo(app, "agent.stop")).toEqual([{ id: "w" }]);
    expect(railCallsTo(app, "terminal.kill")).toEqual([]);
  });

  it("u2694b_a_group_offers_remove_only", async () => {
    const { app } = await mountRail([workstream("g")]);

    open("g");

    expect(app.menuLabels()).toEqual([copy.snooze, copy.startDoor, copy.addMenu, copy.openInMenu, copy.shareWith, copy.settingsMenu, copy.remove]);
    expect(entry(app, copy.openInMenu).children?.map(child => child.label)).toEqual([copy.finder, copy.editorApp]);
    expect(entry(app, copy.settingsMenu).children?.map(child => child.label)).toEqual([copy.alertsAt("All"), copy.alertsAt("Default"), copy.alertsAt("Quiet"), copy.phoneAccess]);
  });

  it.each([
    [copy.skipPermissions, true, "normal"],
    [copy.skipPermissions, false, "yolo"],
  ] as const)("u2694d_%s_resumes_in_the_requested_mode", async (action, yolo, mode) => {
    const { app } = await mountRail([agent("a", "working", "busy", { yolo, has_conversation: true })]);
    app.handlers["agent.resume"] = () => {
      const resumed = agent("a", "working", "busy", { yolo: !yolo });
      app.handlers["rail.tree"] = () => [resumed];

      return resumed;
    };

    open("a");
    await app.pickMenu(action);
    open("a");

    expect(app.menuLabels()).not.toContain(action);
    expect(railCallsTo(app, "agent.resume")).toEqual([{ id: "a", mode }]);
  });

  it.each([
    ["stopped", false, false, false, [copy.snooze, copy.startDoor], false],
    ["running", true, false, true, [copy.settle, copy.snooze, copy.stop, copy.restart], true],
    ["yolo", true, true, false, [copy.snooze, copy.stop], true],
    ["stopped-yolo", false, true, false, [copy.snooze, copy.startDoor], false],
    ["resumable", false, false, true, [copy.settle, copy.snooze, copy.resume], true],
  ] as const)("u3812_a_row_menu_lists_only_the_actions_its_state_allows_%s", async (_state, running, yolo, can_resume, actions, offersYolo) => {
    const { app } = await mountRail([door("w", running ? "idle" : "done", "ready", { yolo, can_resume, has_conversation: can_resume })], running ? [] : [exitedTerminal("w", 0)]);

    open("w");

    expect(app.menuLabels()).toEqual([...actions, copy.addMenu, copy.openInMenu, copy.copyLink, copy.shareWith, copy.rename, ...(can_resume ? [copy.regenerateName] : []), copy.settingsMenu, copy.remove]);
    expect(entry(app, copy.openInMenu).children?.map(child => child.label)).toEqual([copy.finder, copy.editorApp]);
    expect(entry(app, copy.shareWith).children?.map(child => child.label)).toEqual([copy.withSomeone]);
    expect(entry(app, copy.settingsMenu).children?.map(child => child.label)).toEqual([copy.alertsAt("All"), copy.alertsAt("Default"), copy.alertsAt("Quiet"), copy.phoneAccess, ...(offersYolo ? [copy.skipPermissions] : [])]);
    expect(entry(app, copy.settingsMenu).children?.find(child => child.label === copy.skipPermissions)?.checked ?? yolo).toBe(yolo);
  });

  it("u7190_the_agent_row_menu_has_no_work_progress", async () => {
    const { app } = await mountRail([agent("a", "working", "busy"), agent("b", "done", "stopped")], [exitedTerminal("b", 0)]);

    for (const id of ["a", "b"]) {
      open(id);

      expect(app.menuLabels()).not.toContain("Work progress");
    }
  });

  it("u4322a_inapplicable_actions_are_absent", async () => {
    const { app } = await mountRail([door("w", "done", "stopped", { yolo: true })], [exitedTerminal("w", 0)]);

    open("w");

    const items = app.shownMenus.at(-1)!.items;
    expect(items.some(item => item.id === "send")).toBe(false);
    expect(items.every(item => item.enabled)).toBe(true);
  });

  it("u2694d_a_failed_resume_shows_the_failure_line", async () => {
    const { app } = await mountRail([agent("a", "working", "busy", { has_conversation: true })]);
    const failure = new RpcError(-32003, "already running");

    app.handlers["agent.resume"] = () => { throw failure; };

    open("a");
    await app.pickMenu(copy.skipPermissions);

    await waitFor(() => expect(document.body.textContent).toContain(failure.message));
  });

  it("u4322b_native_choice_dispatches_once", async () => {
    const { app } = await mountRail([workstream("w1"), agent("a", "working", "busy", { parent: "w1" }), workstream("w2", { order: 1 }), agent("c", "working", "busy", { parent: "w2" }), agent("x", "done", "done")], [exitedTerminal("x", 0)]);
    app.handlers["daemon.ping"] = () => ({ pong: true, pid: 1, project: "/p", projectKey: "p-1", contract: { fingerprint: "", methods: [] } });
    // SAFETY: the Message of the answer is never read by the menu.
    app.handlers["message.send"] = () => ({}) as never;

    open("a");
    await app.pickMenu(copy.shareWith);
    expect(railCallsTo(app, "message.send")).toEqual([]);
    await app.closeMenu();
    open("a");
    await app.pickMenu(copy.sendTo("c"));

    await waitFor(() => expect(railCallsTo(app, "message.send")).toEqual([
      { to: "c", kind: "note", body: "roundup://agent/a?project=p-1\nrup link read roundup://agent/a?project=p-1", replyTo: null },
    ]));
    expect(app.calls.filter(call => ["terminal.write", "agent.spawn", "agent.resume", "rail.startDoor"].includes(call.method))).toEqual([]);
  });

  it("u2694c_copy_link_writes_the_link", async () => {
    const { app } = await mountRail([agent("a", "working", "busy", { has_conversation: true })]);
    const write = vi.fn(async () => {});
    vi.spyOn(app, "clipboardWrite").mockImplementation(write);
    app.handlers["daemon.ping"] = () => ({ pong: true, pid: 1, project: "/p", projectKey: "p-1", contract: { fingerprint: "", methods: [] } });

    open("a");
    await app.pickMenu(copy.copyLink);

    await waitFor(() => expect(write).toHaveBeenCalledWith("roundup://agent/a?project=p-1"));
  });

  it("u2694a_choosing_an_item_runs_its_action_and_null_runs_nothing", async () => {
    const { app } = await mountRail([agent("a", "idle", "idle")]);
    app.handlers["agent.stop"] = () => ({});

    open("a");
    await app.closeMenu();
    expect(railCallsTo(app, "agent.stop")).toEqual([]);
    open("a");
    await app.pickMenu(copy.stop);

    await waitFor(() => expect(railCallsTo(app, "agent.stop")).toEqual([{ id: "a" }]));
  });
});

it("u3515a_send_offers_other_project_receivers_in_rail_order", async () => {
  const foreign = await mountRail([agent("foreign", "idle", "ready")], [], undefined, () => true, {}, [], { name: "B", path: "/b" });

  const { app, rail } = await mountRail([
    door("w1", "idle", "ready"),
    agent("a", "idle", "ready", { parent: "w1" }),
    agent("b", "idle", "ready", { parent: "w1", order: 1 }),
    door("w2", "idle", "ready", { order: 1 }),
    agent("c", "idle", "ready", { parent: "w2" }),
    agent("root", "idle", "ready", { order: 2 }),
  ], [], undefined, () => true, {}, [], { name: "A", path: "/a" });

  rail.select("b");
  rail.toggleCollapsed("w2");
  flush();
  fireEvent.contextMenu(document.querySelector('.rail-row[data-id="a"]')!, { clientX: 120, clientY: 80 });
  expect(entry(app, copy.shareWith).children?.filter(child => child.id.startsWith("send:")).map(child => child.label)).toEqual(["w1", "b", "w2", "c", "root"].map(copy.sendTo));
  expect(foreign.app.shownMenus).toEqual([]);
});


it("u3515a_source_identity_follows_the_object_not_selection", async () => {
  for (const kind of ["shell", "run", "publication"]) {
    if (kind === "publication") {
      const { app, connected } = await mountAskBar([], null, [agent("a", "idle", "ready")]);
      app.handlers["deliverable.list"] = () => [{
        id: "publication", project: "p", maker: { kind: "agent", id: "a", parent: null }, maker_name: "a", home: null,
        title: "Result", published_at: 1792713600000,
        target: { kind: "external", url: "https://example.com/result", availability: "not-checked" },
      }];
      app.emit(event({ name: "deliverable.changed" }));
      connected.showView("made");
      const made = await screen.findByRole("region", { name: copy.deliverables });
      fireEvent.contextMenu(await within(made).findByRole("listitem"));
      expect(entry(app, copy.sendToAgentMenu).children?.map(child => child.id)).toEqual(["send:a"]);
      await app.closeMenu();
    } else {
      const tree = kind === "shell" ? [workstream("w"), agent("a", "idle", "ready", { parent: "w" })] : [agent("a", "idle", "ready")];
      const { app } = await mountBubbles(kind === "shell" ? "w" : "a", [info(kind, { owner: kind === "shell" ? "w" : "a" })], tree);
      fireEvent.contextMenu(await waitFor(() => document.querySelector(".terminal-tab-pair") ?? Promise.reject(new Error("No Terminal tab"))));
      expect(entry(app, copy.sendToAgentMenu).children?.map(child => child.id)).toEqual(["send:a"]);
      await app.closeMenu();
    }

    cleanup(); window.localStorage.clear();
  }
});

it("u3515d_exhausted_targets_preserve_picker_policy_and_native_omission", async () => {
  const actionCalls = (app: { calls: { method: string }[] }) => app.calls.filter(call => ["message.send", "terminal.write", "agent.spawn", "agent.resume", "rail.startDoor", "todo.move", "todo.assign", "todo.setBlockers", "todo.reorder", "rail.move", "pad.setOwner"].includes(call.method));

  const cases: { name: string; run: () => Promise<void> }[] = [
    ...([["agent", false], ["agent", true], ["door", false], ["door", true]] as const).map(([kind, exited]) => ({ name: `${kind} link: only source is eligible${exited ? "; peer exited" : ""}`, run: async () => {
      const { app } = await mountRail([kind === "agent" ? agent("a", "idle", "ready") : door("a", "idle", "ready"), ...(exited ? [agent("x", "done", "ended", { order: 1 })] : [])], exited ? [exitedTerminal("x", 0)] : []);
      open("a");
      expect(app.shownMenus.at(-1)!.items.flatMap(item => item.children ?? []).some(child => child.id.startsWith("send:"))).toBe(false);
      await app.closeMenu();
      expect(actionCalls(app)).toEqual([]);
    } })),
    { name: "Rail row chords: only itself at the current root", run: async () => {
      const { app } = await mountRail([workstream("w")]);
      const row = rowOf("w");

      row.focus();

      for (const key of ["ArrowUp", "ArrowDown", "ArrowRight", "ArrowLeft"]) fireEvent.keyDown(row, { key, code: key, altKey: true });
      await new Promise(resolve => setTimeout(resolve));
      expect(actionCalls(app)).toEqual([]);
    } },
    { name: "Terminal tab: no eligible receiver", run: async () => {
      const { app } = await mountBubbles(null, [info("shell", { owner: "/p" })], []);
      const tab = await waitFor(() => document.querySelector(".terminal-tab-pair") ?? Promise.reject(new Error("No Terminal tab")));
      fireEvent.contextMenu(tab);
      expect(app.menuLabels()).not.toContain(copy.sendToAgentMenu);
      await app.closeMenu();
      expect(actionCalls(app)).toEqual([]);
    } },
    { name: "Published output: no eligible receiver", run: async () => {
      const { app, connected } = await mountAskBar([], null, []);
      app.handlers["deliverable.list"] = () => [{
        id: "publication", project: "p", maker: USER, maker_name: "Me", home: null,
        title: "Result", published_at: 1792713600000,
        target: { kind: "external", url: "https://example.com/result", availability: "not-checked" },
      }];
      app.emit(event({ name: "deliverable.changed" }));
      connected.showView("made");
      const made = await screen.findByRole("region", { name: copy.deliverables });
      fireEvent.contextMenu(await within(made).findByRole("listitem"));
      expect(app.menuLabels()).not.toContain(copy.sendToAgentMenu);
      await app.closeMenu();
      expect(actionCalls(app)).toEqual([]);
    } },
    { name: "Todo owner drags: the current destination is never a drop target", run: async () => {
      const lane = await openLane(1512, "dark", "u3515-owner-guard");

      try {
        await lane.seedTodos(["one"], false);
        await lane.evaluate(`(async () => {
          const app = window.__fake.app;
          const todo = (await app.rpc('todo.list', null))[0];
          await app.rpc('todo.assign', { id: todo.id, owner: { kind: 'user', id: 'you', parent: null } });
          app.handlers['rail.tree'] = () => [];
          app.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'rail.changed' });
          return true;
        })()`);

        await lane.evaluate(`(() => { const tab = document.querySelector('#shelf-tab-todos'); if (tab.getAttribute('aria-expanded') !== 'true') tab.click(); return true; })()`);
        await lane.until(`!!document.querySelector('.shelf [data-shelf-group="me"] .todo-row-button')`);
        await lane.evaluate(`(() => { const control = document.querySelector('.shelf [data-shelf-group="me"] .shelf-group-control'); if (control.getAttribute('aria-expanded') === 'false') control.click(); return true; })()`);

        const points = await lane.evaluate<{ from: { x: number; y: number }; to: { x: number; y: number } }>(`(() => {
          const point = element => { const box = element.getBoundingClientRect(); return { x: Math.round(box.left + box.width / 2), y: Math.round(box.top + box.height / 2) }; };
          return { from: point(document.querySelector('.shelf .todo-row-button')), to: point(document.querySelector('.shelf [data-shelf-group="me"] .shelf-group-head')) };
        })()`);

        await lane.resetCalls();
        await lane.browser("mouse", "move", String(points.from.x), String(points.from.y));
        await lane.browser("mouse", "down");
        await lane.browser("mouse", "move", String(points.from.x + 6), String(points.from.y - 6));
        await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
        await lane.browser("mouse", "move", String(points.to.x), String(points.to.y));
        expect(await lane.evaluate<boolean>(`!document.querySelector('.shelf [data-shelf-group="me"][data-drop-target]')`)).toBe(true);
        await lane.browser("mouse", "up");
        await lane.until("!document.querySelector('[data-dnd-placeholder]')");
        expect((await lane.calls()).filter(call => ["todo.assign", "todo.reorder"].includes(call.method))).toEqual([]);
      } finally { await lane.close(); }
    } },
    { name: "blocker: only the Todo itself", run: async () => {
      const { app } = await mountTodos([todo(1)]);
      const focusedRow = await screen.findByRole("button", { name: /Idle #1 / });
      focusedRow.focus();
      fireEvent.keyDown(focusedRow, { key: "Enter", code: "Enter" });
      const trigger = await within(await screen.findByRole("complementary", { name: copy.drawer })).findByRole<HTMLButtonElement>("button", { name: /^Blocked by/ });
      expect(trigger.disabled).toBe(false);
      
      trigger.focus();
      expect(document.activeElement).toBe(trigger);

      for (const key of ["Enter", " ", "ArrowDown", "ArrowUp"]) fireEvent.keyDown(trigger, { key });
      fireEvent.click(trigger);
      await screen.findByRole("combobox", { name: /^Blocked by/ });
      expect(screen.queryAllByRole("option")).toEqual([]);
      expect(actionCalls(app)).toEqual([]);
    } },
    { name: "Shared Pads offer no assignment", run: async () => {
      const { app, connected } = await openShelf([padOf("mine", USER)]);
      app.handlers["rail.tree"] = () => [];
      await connected.rail.refresh();
      const me = document.querySelector<HTMLElement>('[data-shelf-group="unassigned"] .shelf-group-control');

      if (me?.getAttribute("aria-expanded") === "false") fireEvent.click(me);
      screen.getByRole("button", { name: "mine" }).focus();
      const button = screen.getByRole("button", { name: "mine" });
      fireEvent.contextMenu(button);
      expect(app.menuLabels()).not.toContain(copy.assign);
      await app.closeMenu();
      expect(actionCalls(app)).toEqual([]);
      fireEvent.contextMenu(button);
      expect(app.menuLabels()).not.toContain(copy.sendToAgentMenu);
      await app.closeMenu();
      button.focus();
      fireEvent.keyDown(button, { key: "o", code: "KeyO" });
      expect(screen.queryByRole("menu")).toBeNull();
      expect(actionCalls(app)).toEqual([]);
    } },
    { name: "Todo Home and nesting keys: root and itself only; assignment keeps New Workstream", run: async () => {
      const { app, connected } = await mountTodos([todo(1, { owner: USER, title: "review" })]);
      app.handlers["rail.tree"] = () => [];
      await connected.rail.refresh();
      const me = document.querySelector<HTMLElement>('[data-shelf-group="unassigned"] .shelf-group-control');

      if (me?.getAttribute("aria-expanded") === "false") fireEvent.click(me);
      const button = await screen.findByRole("button", { name: /Idle #1 / });
      fireEvent.contextMenu(button);
      expect(app.menuLabels()).not.toContain(copy.sendToAgentMenu);
      await app.closeMenu();
      button.focus();
      fireEvent.keyDown(button, { key: "Tab" });
      fireEvent.keyDown(button, { key: "Tab", shiftKey: true });
      fireEvent.keyDown(button, { key: "Enter", code: "Enter" });
      fireEvent.keyDown(button, { key: "Enter", code: "Enter" });
      fireEvent.keyDown(button, { key: "Escape", code: "Escape" });
      fireEvent.keyDown(button, { key: "t", code: "KeyT" });
      await waitFor(() => expect(document.querySelector("[data-triage=on]")).not.toBeNull());
      fireEvent.keyDown(button, { key: "w", code: "KeyW" });
      expect(screen.queryByRole("menu")).toBeNull();
      fireEvent.keyDown(button, { key: "a", code: "KeyA" });
      const menu = await screen.findByRole("menu");
      expect(within(menu).getAllByRole("menuitem").map(item => item.id.replace(/^.*-item-/, ""))).not.toContain("me");
      expect(within(menu).getByRole("menuitem", { name: copy.newWorkstreamOffer }).getAttribute("aria-disabled")).not.toBe("true");
      expect(actionCalls(app)).toEqual([]);
    } },
  ];

  for (const each of cases) {
    try { await each.run(); }
    catch (error) { throw new Error(each.name, { cause: error }); }
    finally { cleanup(); window.localStorage.clear(); }
  }
}, 60_000);


it.each([
  {
    name: "Workstream row",
    expected: [["snooze", "1"], ["stop", "1"], ["add", "3"], ["open-in", "3"], ["copy-menu", "3"], ["share-menu", "3"], ["rename", "4"], ["settings", "4"], ["remove", "5"]],
    receivers: ["a"],
    mount: async () => {
      const { app } = await mountRail([door("w", "idle", "ready"), agent("a", "idle", "ready")]);

      return { app, target: rowOf("w") };
    },
  },
  {
    name: "Agent row",
    expected: [["settle", "1"], ["snooze", "1"], ["stop", "1"], ["hand-off", "1"], ["open-in", "3"], ["copy-menu", "3"], ["share-menu", "3"], ["rename", "4"], ["make-workstream", "4"], ["save-as-mode", "4"], ["settings", "4"], ["remove", "5"]],
    receivers: ["b"],
    mount: async () => {
      const { app } = await mountRail([agent("a", "idle", "ready", { can_make_workstream: true, can_save_as_mode: true }), agent("b", "idle", "ready", { order: 1 })]);

      return { app, target: rowOf("a") };
    },
  },
  {
    name: "Workstream row waiting on a Todo",
    expected: [["snooze", "1"], ["start-now", "1"], ["dequeue", "1"], ["add", "3"], ["open-in", "3"], ["share-menu", "3"], ["settings", "4"], ["remove", "5"]],
    receivers: [],
    mount: async () => {
      const { app, connected } = await mountRail([workstream("first"), workstream("middle", { order: 1 }), workstream("last", { order: 2 })]);
      app.handlers["workstream.queue"] = () => ({ entries: ["first", "middle", "last"].map((workstream, index) => ({ workstream, start: { kind: "afterTodo" as const, todo: index + 1 } })) });
      await connected.queue.refresh();

      return { app, target: rowOf("middle") };
    },
  },
  {
    name: "Project tab",
    expected: [["folder", "3"], ["editor", "3"], ["copy-link", "3"], ["rename", "4"], ["alerts", "4"], ["project-settings", "4"], ["call-it-a-day-all", "4.5"], ["close", "5"]],
    receivers: [],
    mount: async () => {
      const { app } = await openTabs({ api: [agent("a", "idle", "ready", { can_call_it_a_day: true })] });

      return { app, target: tab("api") };
    },
  },
  {
    name: "Terminal tab",
    expected: [["send", "3"], ["copy-link", "3"], ["rename", "4"], ["close", "5"]],
    receivers: ["a"],
    mount: async () => {
      const { app, container } = await mountBubbles("w", [info("shell", { owner: "w" })], [workstream("w"), agent("a", "idle", "ready", { parent: "w" })]);

      return { app, target: container.querySelector(".terminal-tab-pair")! };
    },
  },
  {
    name: "Terminal Bubble bar",
    expected: [["send", "3"], ["copy-link", "3"], ["rename", "4"], ["close", "5"]],
    receivers: ["a"],
    mount: async () => {
      const { app } = await mountBubbles("w", [info("shell", { owner: "w" })], [workstream("w"), agent("a", "idle", "ready", { parent: "w" })]);

      return { app, target: document.querySelector(".bubble:not([hidden]) .bubble-header")! };
    },
  },
  {
    name: "Work-item Pad",
    expected: [["open", "0"], ["send", "3"], ["copy-link", "3"], ["rename", "4"], ["delete", "5"]],
    receivers: ["a", "b"],
    mount: async () => {
      const { app, connected } = await openShelf([padOf("notes", { kind: "agent", id: "a", parent: null })]);
      app.handlers["rail.tree"] = () => [agent("a", "idle", "ready"), agent("b", "idle", "ready", { order: 1 })];
      await connected.rail.refresh();
      const disclosure = document.querySelector<HTMLElement>('[data-shelf-group="a"] .shelf-group-control');

      if (disclosure?.getAttribute("aria-expanded") === "false") fireEvent.click(disclosure);

      return { app, target: (await screen.findByText("notes")).closest("[data-shelf-row]")! };
    },
  },
  {
    name: "Work-item Todo",
    expected: [["open", "0"], ["complete", "2"], ["send", "3"], ["copy-link", "3"], ["rename", "4"], ["assign", "4"], ["move", "4"], ["move-up", "4"], ["move-down", "4"], ["delete", "5"]],
    receivers: ["a", "b"],
    mount: async () => {
      const owner = { kind: "agent" as const, id: "a", parent: null };
      const { app } = await mountTodos([1, 2, 3].map(id => todo(id, { owner, creator: owner })), true, [agent("a", "idle", "ready"), agent("b", "idle", "ready", { order: 1 }), workstream("other", { order: 2 })]);
      const disclosure = document.querySelector<HTMLElement>('[data-shelf-group="a"] .shelf-group-control');

      if (disclosure?.getAttribute("aria-expanded") === "false") fireEvent.click(disclosure);
      const todos = screen.getByRole("region", { name: copy.todos });

      return { app, target: (await within(todos).findByText("todo 2")).closest("[data-todo]")! };
    },
  },
  {
    name: "Ask published output",
    expected: [["send", "3"], ["copy-link", "3"]],
    receivers: ["a"],
    mount: async () => {
      const { app, connected } = await mountAskBar([], null, [agent("a", "idle", "ready")]);
      app.handlers["deliverable.list"] = () => [{
        id: "publication", project: "p", maker: USER, maker_name: "Me", home: null,
        title: "Result", published_at: 1792713600000,
        target: { kind: "external", url: "https://example.com/result", availability: "not-checked" },
      }];
      app.emit(event({ name: "deliverable.changed" }));
      connected.showView("made");
      const made = await screen.findByRole("region", { name: copy.deliverables });

      return { app, target: await within(made).findByRole("listitem") };
    },
  },
])("u4409a_each_surface_projects_ordered_nonempty_groups: $name", async ({ mount, expected, receivers }) => {
  const { app, target } = await mount();
  const before = app.calls.length;
  const clipboard = [...app.clipboardWrites];

  fireEvent.contextMenu(target, { clientX: 120, clientY: 80 });
  await waitFor(() => expect(app.shownMenus).toHaveLength(1));
  const items = app.shownMenus[0]!.items;

  expect(items.map(item => [item.id, item.group])).toEqual(expected);
  const sends = [...items, ...items.flatMap(item => item.children ?? [])].flatMap(item => item.id === "send" ? item.children ?? [] : item.id.startsWith("send:") && item.label.startsWith(copy.sendTo("")) ? [item] : []);

  expect(sends.map(item => item.id.replace("send:", ""))).toEqual(receivers);

  if (expected.some(([id]) => id === "add")) {
    expect(items.find(item => item.id === "add")?.children?.map(item => item.id)).toEqual(["add-todo", "add-pad", "add-terminal"]);
  }

  await app.closeMenu();
  expect(app.calls.slice(before).filter(call => !["rail.tree", "terminal.list", "terminal.snapshot", "todo.list", "pad.list", "workstream.queue", "deliverable.list", "ask.list", "phone.looking", "phone.hidden"].includes(call.method))).toEqual([]);
  expect(app.clipboardWrites).toEqual(clipboard);
});

it.each([copy.todo, copy.pad, copy.addTerminalMenu])("u4322a_add_uses_the_clicked_workstream_%s", async child => {
  const { app } = await mountApp(app => {
    app.handlers["rail.tree"] = () => [workstream("selected"), workstream("clicked", { order: 1 }), agent("peer", "idle", "ready", { order: 2 })];
    app.handlers["agent.spawn"] = () => agent("new", "idle", "ready", { parent: "clicked" });
    app.handlers["todo.create"] = () => todo(42);
    app.handlers["todo.move"] = () => todo(42, { home: "clicked" });
    app.handlers["pad.create"] = () => padOf("created", USER);
    app.handlers["pad.move"] = () => ({ ...padOf("created", USER), home: "clicked" });
    app.handlers["terminal.open"] = () => ({ terminal_id: "created-terminal" });
  });

  select("selected");
  open("clicked");
  await app.pickMenu(child);

  if (child === copy.todo) {
    const field = await screen.findByRole("textbox", { name: copy.newTodoTitle });
    fireEvent.input(field, { target: { value: "created" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(rpcCalls(app, "todo.move")).toEqual([{ id: 42, home: "clicked" }]));
  } else if (child === copy.pad) {
    const field = await screen.findByRole("textbox", { name: copy.padName });
    fireEvent.input(field, { target: { value: "created" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(rpcCalls(app, "pad.move")).toEqual([{ name: "created", home: "clicked" }]));
  } else await waitFor(() => expect(rpcCalls(app, "terminal.open")).toEqual([{ workstream: "clicked", cols: 100, rows: 30 }]));
  expect(rpcCalls(app, "rail.startDoor")).toEqual([]);
});
