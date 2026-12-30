import { flush } from "solid-js";
import { openAsk } from "../ask/askFixture";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "../App";
import { fakeEmulators } from "../terminal/paneHarness";
import { todoHandlers } from "../testing/stores";
import { todo } from "../todos/testHarness";
import type { ConnectedProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { agent, info, workstream } from "../testing/nodes";
import { leaderArmed, endLeader } from "./registry";

const draft = "  unfinished work 🐈\nexact  ";

const press = (code: string, options: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { code, key: code === "Slash" ? "/" : code.replace("Key", "").toLowerCase(), bubbles: true, cancelable: true, ...options });
  document.activeElement!.dispatchEvent(event);
  flush();

  return event;
};

afterEach(() => { cleanup(); endLeader(); localStorage.clear(); });

const places = ["rail", "centre", "agent-terminal", "bubble", "shelf", "first-control", "first-frame"] as const;

const first = ["first-control", "first-frame"] as const;

// Chords that change the selection or open something that stays run last.
const chords = ["help", "leader", "ask", "capture", "prompt", "terminal", "agent"] as const;

type Place = typeof places[number] | "header" | "drawer" | "rename" | "textarea" | "select" | "editable" | "terminal-screen";

type Row = { place: Place; native: boolean; choose: boolean; pressed: readonly typeof chords[number][] };

const rows: Row[] = [
  // A chord before moves the bubble's and the Shelf's target, so those two places start anew for each chord.
  ...places.flatMap((place): Row[] => place === "bubble" || place === "shelf"
    ? chords.map(chord => ({ place, native: false, choose: false, pressed: [chord] }))
    : [{ place, native: false, choose: false, pressed: chords }]),
  ...places.map(place => ({ place, native: true, choose: place.startsWith("first"), pressed: ["capture"] as const })),
  ...(["header", "drawer", "rename", "textarea", "select", "editable", "terminal-screen"] as const).map(place => ({ place, native: false, choose: false, pressed: ["help"] as const })),
  ...first.map(place => ({ place, native: false, choose: true, pressed: ["capture"] as const })),
];

it.each(rows)("u4324b_app_chords_follow_focus: $place / native=$native / choose=$choose / $pressed", async ({ place, native, choose, pressed }) => {
  const first = place.startsWith("first");
  const app = createFakeApp();

  if (!first) app.add("/p");
  app.chooser.path = choose ? "/chosen" : null;
  const nativeShow = vi.fn(async () => {});

  if (native) app.capture = {
    configure: async () => {}, show: nativeShow, dismiss: async () => {}, publish: async () => {}, act: async () => {},
    onRequested: () => () => {}, onAction: () => () => {}, onState: () => () => {},
  };
  const nodes = [workstream("home"), agent("a1", "idle", "ready", { parent: "home" })];
  const shells = [info("existing", { owner: "home", title: "existing" })];
  app.handlers["rail.tree"] = () => nodes;
  app.handlers["terminal.list"] = () => [...shells, info("t-a1", { owner: "a1" })];
  app.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 24, after: 0, data: "" });
  app.handlers["terminal.resize"] = () => null;
  const store = { todos: [todo(1, { title: "Selected work", home: "home" })] };
  Object.assign(app.handlers, todoHandlers(store, () => {}));
  let connection: ConnectedProject | undefined;
  const connected = () => connection!;
  const emulators = fakeEmulators();
  const fixture = first ? null : { connected, store, shells };
  const chooser = vi.spyOn(app, "chooseProjectPath");
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} createEmulator={id => {
    const emulator = emulators.factory(id);
    const show = emulator.show;
    const bind = emulator.bind;

    emulator.bind = next => { bind?.(next); id = next; };

    emulator.show = (host, focus) => {
      const size = show(host, false);
      const input = document.createElement("textarea");
      input.dataset.terminal = id;
      host.replaceChildren(input);

      if (focus !== false) input.focus();
      emulator.focus = () => input.focus();

      return size;
    };

    return emulator;
  }} prepareIdle={open => { connection = open; }} />);

  if (!first) await screen.findByRole("region", { name: "Rail" });
  const daemon = app;
  const calls = (method: string) => daemon.calls.filter(call => call.method === method);
  daemon.handlers["agent.spawn"] = () => { const spawned = agent("new", "idle", "ready"); nodes.push(spawned);

 return spawned; };

  daemon.handlers["terminal.open"] = () => { shells.push(info("shell", { owner: "home" }));

 return { terminal_id: "shell" }; };

  let target: HTMLElement;

  if (first) {
    target = await screen.findByRole("button", { name: "Choose Project…" });

    if (place === "first-frame") target = document.querySelector<HTMLElement>(".centre")!;
  } else {
    await waitFor(() => expect(document.querySelector('[role="treeitem"]')).not.toBeNull());
    await openAsk();
    const editor = screen.getByLabelText("Ask", { selector: '[role="textbox"]' });
    fireEvent.input(editor, { target: { value: draft } });
    flush();

    fireEvent.keyDown(editor, { key: "Escape", code: "Escape" });
    await waitFor(() => expect(document.querySelectorAll('[role="textbox"][aria-label="Ask"]')).toHaveLength(0));

    fixture!.store.todos[0]!.home = "home";

    fixture!.connected().rail.select("home");
    flush();

    if (place === "agent-terminal" || place === "terminal-screen") {
      fixture!.connected().rail.select("a1");
      await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("t-a1"));
      target = document.querySelector<HTMLElement>(place === "terminal-screen" ? ".pane-screen" : '.pane-screen [data-terminal="t-a1"]')!;
    } else if (place === "bubble") {
      fireEvent.click(await screen.findByRole("button", { name: "existing" }));
      await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("existing"));
      target = document.querySelector<HTMLElement>('[data-terminal="existing"]')!;
    } else if (place === "shelf" || place === "drawer") {
      press("KeyK", { metaKey: true }); press("KeyB");
      await waitFor(() => expect(document.querySelector(".todo-row-button")).not.toBeNull());
      target = document.querySelector<HTMLElement>(".todo-row-button")!;

      if (place === "drawer") {
        target.focus();
        fireEvent.keyDown(target, { key: "Enter", code: "Enter" });
        await waitFor(() => expect(document.querySelector(".drawer[data-open=true] button")).not.toBeNull());
        target = document.querySelector<HTMLElement>(".drawer[data-open=true] button")!;
      }
    } else if (place === "rename") {
      const row = document.querySelector<HTMLElement>('.rail-row[data-id="home"]')!;
      row.focus();
      fireEvent.keyDown(row, { key: "F2", code: "F2" });
      await waitFor(() => expect(document.querySelector(".rail-row input")).not.toBeNull());
      target = document.querySelector<HTMLElement>(".rail-row input")!;
    } else if (["textarea", "select", "editable"].includes(place)) {
      target = document.createElement(place === "editable" ? "div" : place);

      if (place === "editable") {
        target.setAttribute("contenteditable", "true");
        const child = target.appendChild(document.createElement("span"));
        child.tabIndex = 0;
        document.querySelector(".centre")!.appendChild(target);
        target = child;
      } else document.querySelector(".centre")!.appendChild(target);
    } else if (place === "header") target = screen.getByRole("tab", { name: "p" });
    else target = document.querySelector<HTMLElement>(place === "rail" ? '.rail-row[data-id="home"]' : ".centre")!;
  }

  const received = vi.fn();
  // listener-owner: the test spies on what reaches the target; the App removes it with the render.
  target.addEventListener("keydown", received);

  for (const chord of pressed) {
    target.tabIndex = -1;
    target.focus();
    expect(document.activeElement).toBe(target);
    const selected = fixture?.connected().rail.selected();
    const benchState = () => [...["data-shelf", "data-shelf-maximised"].map(name => document.querySelector(".window")?.getAttribute(name)), document.querySelector(".drawer[data-open=true]") !== null].join();
    const shelfBefore = benchState();
    const original = fixture?.connected().drafts.list().find(record => record.destination.surface === "ask" && record.value.text === draft);
    received.mockClear();

    const event = chord === "help" ? press("Slash", { key: "?", shiftKey: true })
      : chord === "ask" ? press("Slash", { metaKey: true })
      : chord === "leader" ? press("KeyK", { metaKey: true })
      : press(chord === "agent" || chord === "prompt" ? "KeyN" : "KeyT", { metaKey: true, shiftKey: chord === "prompt", altKey: chord === "capture" });

    const excludedHelp = chord === "help" && ["agent-terminal", "bubble", "terminal-screen", "rename", "textarea", "select", "editable"].includes(place);

    if (chord === "help") {
      if (excludedHelp) { expect(event.defaultPrevented).toBe(false); expect(screen.queryByRole("dialog")).toBeNull(); }
      else {
        await screen.findByRole("dialog", { name: "Help" });
        await waitFor(() => expect(document.activeElement).toBe(document.querySelector(".help")));
        press("Escape", { key: "Escape" });
        await waitFor(() => expect(document.activeElement).toBe(target));
        expect(fixture?.connected().rail.selected()).toBe(selected);
      }
    } else if (first) {
      if (chord === "capture") {
        await waitFor(() => expect(chooser).toHaveBeenCalledTimes(1));

        if (choose) {
          if (native) await waitFor(() => expect(nativeShow).toHaveBeenCalledTimes(1));
          else await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Capture a Todo" })));
        }

        expect(calls("todo.create")).toHaveLength(0);
      }

      expect(calls("agent.spawn")).toHaveLength(0);
      expect(calls("terminal.open")).toHaveLength(0);
      expect(leaderArmed()).toBe(false);

      if (!choose || native) expect(screen.queryByRole("dialog")).toBeNull();
    } else if (chord === "agent") {
      await waitFor(() => expect(calls("agent.spawn")).toHaveLength(1));
      expect(calls("agent.spawn")[0]?.params).toMatchObject({ cwd: "/p", parent: null });
    } else if (chord === "terminal") {
      await waitFor(() => expect(calls("terminal.open")).toHaveLength(1));
      expect(calls("terminal.open")[0]?.params).toEqual({ workstream: "home", cols: 100, rows: 30 });
      await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));
    }
    else if (chord === "capture" && native) {
      await waitFor(() => expect(nativeShow).toHaveBeenCalledTimes(1));
      press("KeyT", { metaKey: true, altKey: true, repeat: true });
      expect(nativeShow).toHaveBeenCalledTimes(1);
      expect(calls("todo.create")).toHaveLength(0);
    } else if (chord === "prompt" || chord === "capture") {
      const field = await screen.findByRole("textbox", { name: chord === "capture" ? "Capture a Todo" : "Work" });
      await waitFor(() => expect(document.activeElement).toBe(field));
      expect(calls("agent.spawn")).toHaveLength(0);
      expect(calls("todo.create")).toHaveLength(0);

      if (chord === "capture") {
        press("KeyT", { metaKey: true, altKey: true, repeat: true });
        expect(document.activeElement).toBe(field);
        expect(fixture!.connected().rail.selected()).toBe(selected);
      }
    } else if (chord === "leader") {
      expect(leaderArmed()).toBe(true);
      expect(document.activeElement).toBe(target);
      press("KeyB");
      expect(leaderArmed()).toBe(false);
      expect(benchState()).not.toBe(shelfBefore);
    } else await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Ask", { selector: '[role="textbox"]' })));

    if (!first && !excludedHelp) expect(event.defaultPrevented).toBe(true);

    if (event.defaultPrevented) expect(received).not.toHaveBeenCalled();
    expect(calls("terminal.write")).toHaveLength(0);
    expect(calls("ask.send")).toHaveLength(0);

    if (fixture) expect(fixture.connected().drafts.list().find(record => record.revision === original?.revision)).toEqual(original);

    if (chord === pressed.at(-1)) continue;

    if (chord === "leader") { press("KeyK", { metaKey: true }); press("KeyB"); }
    else if (!first && (chord === "ask" || chord === "capture" || chord === "prompt")) {
      const opened = document.activeElement!;
      fireEvent.keyDown(opened, { key: "Escape", code: "Escape" });
      await waitFor(() => expect(opened.isConnected && document.activeElement === opened).toBe(false));
    }
  }
});
