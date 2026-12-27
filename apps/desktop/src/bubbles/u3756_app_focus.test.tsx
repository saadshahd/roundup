import { makeEventListener } from "@solid-primitives/event-listener";
import { isDoor } from "../state/doorNode";
import { flush } from "solid-js";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, onTestFinished, vi } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import { door, info, workstream } from "../testing/nodes";
import { seedApp, type SeedName } from "../testing/seeds";
import { chooseFooter } from "../rail/railFixture";
import { fakeEmulators } from "../terminal/paneHarness";
import type { ConnectedProject } from "../state/connectedProject";
import type { RailNode } from "@contracts/agent/RailNode";

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); sessionStorage.clear(); });

const mount = async () => {
  const root = createFakeApp();
  root.add("/p");
  const app = root.of("/p");
  let nodes: RailNode[] = [workstream("home"), workstream("other")];
  let live = false;
  let shell = false;
  let owner = "home";
  let finishStart!: () => void;
  let reveal!: () => void;
  let waiting = false;
  let holdTree = false;
  const emulators = fakeEmulators();
  let connected!: ConnectedProject;
  app.handlers["rail.tree"] = async () => {
    if (holdTree) { waiting = true; await new Promise<void>(resolve => { reveal = resolve; }); }

    return nodes;
  };

  app.handlers["terminal.list"] = () => [...(live ? [info("t-home", { owner })] : []), ...(shell ? [info("shell", { owner: "home" })] : [])];
  app.handlers["terminal.open"] = () => { shell = true;

    return { terminal_id: "shell" };
  };

  app.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 24, after: 0, data: "" });
  app.handlers["terminal.resize"] = () => null;
  app.handlers["terminal.write"] = () => null;
  app.handlers["rail.createWorkstream"] = () => { nodes = [...nodes, workstream("made")];

    return nodes[nodes.length - 1]!;
  };

  app.handlers["rail.startDoor"] = ({ id }) => new Promise(resolve => {
    finishStart = () => {
      live = true;
      owner = id;
      const started = door(id, "idle", "ready", { terminal_id: "t-home" });
      nodes = nodes.map(node => node.id === id ? started : node);
      resolve(started);
    };
  });
  render(() => <App app={root} createEmulator={emulators.factory} clock={() => 0} reducedMotion={() => true} prepareIdle={value => { connected = value; }} />);
  await waitFor(() => expect(document.querySelector('.rail-row[data-id="home"]')).not.toBeNull());

  return { app, emulators, connected, hold: () => { holdTree = true; }, waiting: () => waiting, reveal: () => { holdTree = false; reveal(); }, finish: () => finishStart() };
};

it.each(["rail", "ask", "other-row"])("u4011_new_workstream_selection_preserves_newer_focus_%s", async choice => {
  const m = await mount();
  m.hold();
  void m.connected.rail.createWorkstream();
  await waitFor(() => expect(m.waiting()).toBe(true));

  if (choice === "ask") fireEvent.keyDown(document.body, { key: "/", code: "Slash", metaKey: true });
  const ask = choice === "ask" ? await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Ask" }) : null;
  const rail = document.querySelector<HTMLElement>(".rail-scroll")!;
  const other = document.querySelector<HTMLElement>('.rail-row[data-id="other"]')!;

  if (ask) { fireEvent.pointerDown(ask); ask.focus(); }
  else if (choice === "other-row") { fireEvent.pointerDown(other); fireEvent.click(other.querySelector(".name")!); other.focus(); }
  else fireEvent.pointerDown(rail);
  const newer = document.activeElement;
  const terminalFocuses: EventTarget[] = [];
  const observe = (event: FocusEvent) => { if (event.target instanceof HTMLElement && event.target.hasAttribute("data-terminal")) terminalFocuses.push(event.target); };

  const stopObserving = makeEventListener(document, "focusin", observe);
  onTestFinished(stopObserving);
  m.reveal();
  await waitFor(() => expect(m.app.calls.filter(call => call.method === "rail.startDoor")).toHaveLength(1));
  m.finish();
  await waitFor(() => expect(m.connected.rail.nodes.filter(isDoor).find(node => node.id === "made")?.terminal_id).toBe("t-home"));

  if (choice !== "other-row") await waitFor(() => expect(m.emulators.made.get("t-home")?.host).toBeTruthy());
  await waitFor(() => expect(m.connected.rail.doorPending("made")).toBe(false));
  expect(m.connected.rail.selected()).toBe(choice === "other-row" ? "other" : "made");
  stopObserving();
  expect(terminalFocuses).toEqual([]);
  expect(document.activeElement).toBe(newer);

  if (ask) {
    fireEvent.input(ask, { target: { value: "u4011 exact marker" } });
    flush();
    expect(ask.value).toBe("u4011 exact marker");
    expect(document.activeElement).toBe(ask);
  }

  expect(m.app.calls.filter(call => call.method === "rail.createWorkstream")).toHaveLength(1);
  expect(m.app.calls.filter(call => call.method === "rail.startDoor").map(call => call.params)).toEqual([expect.objectContaining({ id: "made" })]);
  expect(m.app.calls.filter(call => call.method === "terminal.write")).toEqual([]);
});

it.each(["origin", "body"])("u3756c_returning_to_origin_or_body_does_not_rearm_old_focus_%s", async ending => {
  const m = await mount();
  m.connected.rail.select("home");
  flush();
  await waitFor(() => expect(document.querySelector(".pane-action")).not.toBeNull());
  const origin = document.querySelector<HTMLElement>('.rail-row[data-id="home"]')!;
  origin.focus();
  fireEvent.click(document.querySelector(".pane-action")!);
  flush();
  await waitFor(() => expect(m.app.calls.filter(call => call.method === "rail.startDoor")).toHaveLength(1));
  fireEvent.keyDown(document.activeElement!, { key: "t", code: "KeyT", metaKey: true });
  flush();
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));

  if (ending === "origin") origin.focus();
  else if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  const expected = document.activeElement;
  m.finish();
  await waitFor(() => expect(m.emulators.made.get("t-home")?.host).toBeTruthy());
  await waitFor(() => expect(m.connected.rail.doorPending("home")).toBe(false));
  expect(document.activeElement).toBe(expected);
  expect(m.app.calls.filter(call => call.method === "terminal.write")).toEqual([]);
});

const mountSeed = async (seed: SeedName) => {
  const controls = seedApp(seed, 0);
  const emulators = fakeEmulators();
  let connected!: ConnectedProject;
  render(() => <App app={controls.app} createEmulator={emulators.factory} clock={() => 0} reducedMotion={() => true} prepareIdle={value => { connected = value; }} />);
  await waitFor(() => expect(document.querySelector(seed === "empty-project" ? ".rail-actions" : ".rail-row")).not.toBeNull());

  return { app: controls.app, emulators, connected: () => connected };
};

const press = (key: string, code: string, init: KeyboardEventInit = {}) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key, code, ...init });
  flush();
};

const found = (selector: string): Promise<HTMLElement> => waitFor(() => {
  const element = document.querySelector<HTMLElement>(selector);
  expect(element).not.toBeNull();

  return element!;
});

const openTodo = async (m: Awaited<ReturnType<typeof mountSeed>>) => {
  const made = await m.app.rpc("todo.create", { title: "Newer Drawer", body: null, blockers: null });
  m.app.handlers["link.read"] = () => ({ kind: "todo", id: String(made.id), todo: made });
  m.app.nativeOpen({ kind: "link", url: `roundup://todo/${made.id}?project=project-0000000000000000` });

  return found(".drawer[data-open=true] .todo-detail-title p[tabindex]");
};

const draftInDrawer = async (m: Awaited<ReturnType<typeof mountSeed>>) => {
  await openTodo(m);
  fireEvent.click(await found(".drawer .todo-add-notes"));
  flush();

  const field = await waitFor(() => {
    const element = document.querySelector<HTMLTextAreaElement>(".drawer textarea");
    expect(element).not.toBeNull();

    return element!;
  });

  field.focus();
  fireEvent.input(field, { target: { value: "exact newer drawer é 😀 " } }); // taste-skill-ignore: Unicode draft probe, not interface decoration.
  flush();

  return () => {
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe("exact newer drawer é 😀 "); // taste-skill-ignore: Unicode draft probe, not interface decoration.
  };
};

const writes = (m: Awaited<ReturnType<typeof mountSeed>>) => m.app.calls.filter(call => call.method === "terminal.write");

it("u3756b_older_appearance_cannot_replace_a_newer_focus_choice_drawer", async () => {
  const m = await mountSeed("empty-project");
  const start = m.app.handlers["rail.startDoor"]!;
  let arrive: (() => void) | undefined;
  m.app.handlers["rail.startDoor"] = params => new Promise(resolve => { arrive = () => resolve(start(params)); });
  await chooseFooter("Workstream");
  await waitFor(() => expect(arrive).toBeDefined());
  const kept = await draftInDrawer(m);

  arrive!();
  await found(".pane-screen [data-terminal]");
  await new Promise(resolve => setTimeout(resolve, 0));
  kept();
  expect(writes(m)).toEqual([]);
});

const lateUserTerminal = async (listFirst: boolean, intervene: boolean) => {
  const m = await mountSeed("selection");
  await found(".terminal-new");
  const open = m.app.handlers["terminal.open"]!;
  let finish: (() => void) | undefined;
  m.app.handlers["terminal.open"] = params => new Promise(resolve => {
    if (listFirst) {
      const result = open(params);
      finish = () => resolve(result);
    } else finish = () => resolve(open(params));
  });
  press("t", "KeyT", { metaKey: true });
  await waitFor(() => expect(finish).toBeDefined());
  const kept = intervene ? await draftInDrawer(m) : null;
  finish!();
  const tab = await found('.terminal-tab[data-bubble="101"]');
  await new Promise(resolve => setTimeout(resolve, 0));

  if (kept) {
    kept();
    fireEvent.click(tab);
    flush();
  }

  await waitFor(() => expect(document.activeElement?.closest('.bubble[data-bubble="101"]')).not.toBeNull());
  m.emulators.made.get(document.activeElement!.getAttribute("data-terminal")!)!.type(new TextEncoder().encode("one"));
  await waitFor(() => expect(writes(m).map(call => call.params)).toEqual([expect.objectContaining({ id: "101", data: btoa("one") })]));
};

it.each(["list", "reply"])("u3756b_a_late_user_terminal_open_%s_first_keeps_the_newer_drawer", first => lateUserTerminal(first === "list", true));

it.each(["list", "reply"])("u3756d_a_late_user_terminal_open_%s_first_takes_initial_focus", first => lateUserTerminal(first === "list", false));

const holdFrames = () => {
  const frames: FrameRequestCallback[] = [];
  const spy = vi.spyOn(window, "requestAnimationFrame").mockImplementation(callback => frames.push(callback));

  return () => {
    spy.mockRestore();
    const held = frames.splice(0);

    for (const callback of held) callback(0);

    return held.length;
  };
};

const holdMicrotasks = () => {
  const queued: (() => void)[] = [];
  const spy = vi.spyOn(globalThis, "queueMicrotask").mockImplementation(task => void queued.push(task));

  return () => {
    spy.mockRestore();
    const held = queued.splice(0);

    for (const task of held) task();

    return held.length;
  };
};

const railChoice = () => {
  const row = document.querySelector<HTMLElement>(".rail-row[data-selected]") ?? document.querySelector<HTMLElement>(".rail-row")!;
  row.focus();
  expect(document.activeElement).toBe(row);

  return row;
};

it.each(["ask", "rail-name", "todo-title"])("u3756b_queued_%s_appearance_yields_to_a_newer_rail_choice", async path => {
  const m = await mountSeed("selection");
  await found(".terminal-new");
  const title = path === "todo-title" ? await openTodo(m) : null;
  const releaseFrames = holdFrames();
  const release = holdMicrotasks();

  if (path === "ask") press("/", "Slash", { metaKey: true });
  else fireEvent.dblClick(title ?? document.querySelector(".rail-row .name")!);
  flush();
  const newer = railChoice();
  expect(release()).toBeGreaterThan(0);
  releaseFrames();
  expect(document.activeElement).toBe(newer);
});

it("u3756b_the_queued_agent_editor_yields_to_the_newer_rail_choice", async () => {
  const m = await mountSeed("tree-40");
  m.connected().rail.select(m.connected().rail.nodes[0]!.id);
  flush();
  const row = await found(".rail-row[data-selected]");
  expect(document.activeElement).not.toBe(row);
  const release = holdMicrotasks();
  fireEvent.keyDown(row, { key: "N", code: "KeyN", metaKey: true, shiftKey: true });
  flush();
  row.focus();
  expect(release()).toBeGreaterThan(0);
  await found(".spawn-prompt-field");
  expect(document.activeElement).toBe(row);
  expect(writes(m)).toEqual([]);
});
