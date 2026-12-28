import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import type { RailNode } from "@contracts/agent/RailNode";
import { afterEach, expect, it } from "vitest";
import { agent, door, event, mode, workstream } from "../testing/nodes";
import { armStartEngine, takeStartEngine } from "../settings/startEngine";
import { chord, mountRail, railCallsTo, settled } from "./railFixture";

afterEach(() => { cleanup(); localStorage.clear(); armStartEngine(null, ""); });

const engines = [
  { id: "first", label: "Claude Code", models: [], efforts: [] },
  { id: "second", label: "OpenCode", models: [], efforts: [] },
];

const mount = async (offered = engines, setup?: Parameters<typeof mountRail>[7]) => {
  const m = await mountRail([workstream("w")], [], undefined, undefined, {}, [], undefined, app => {
    setup?.(app);
    app.handlers["models.list"] = () => ({ engines: offered });
    app.handlers["agent.spawn"] = () => agent("fresh", "idle", "starting");
  });

  return m;
};

const spawn = { cwd: "/p", prompt: null, parent: null, model: null, effort: null };

const openMenu = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Create" }));

  return screen.findByRole("menu");
};

it("u8335_the_menu_holds_an_engine_group_only_when_two_are_offered", async () => {
  await mount();
  const menu = await openMenu();
  const group = await within(menu).findByRole("group", { name: "Engine" });
  expect(within(group).getAllByRole("menuitemradio").map(item => item.textContent)).toEqual(["Automatic", "Claude Code", "OpenCode"]);
  cleanup();
  await mount(engines.slice(0, 1));
  const single = await openMenu();
  await waitFor(() => expect(within(single).getAllByRole("menuitem").length).toBeGreaterThan(0));
  expect(within(single).queryAllByRole("menuitemradio")).toHaveLength(0);
});

it("u8335_picking_an_engine_keeps_the_menu_open_and_the_next_agent_starts_on_it", async () => {
  const m = await mount();
  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  expect(screen.queryByRole("menu")).not.toBeNull();
  expect(within(menu).getByRole("menuitemradio", { name: "OpenCode" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toHaveLength(1));
  expect(railCallsTo(m.app, "agent.spawn")).toEqual([{ ...spawn, engine: "second" }]);
});

it("u8335_the_chords_and_the_default_choice_name_no_engine", async () => {
  const m = await mount();
  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "Automatic" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toHaveLength(1));
  chord("n");
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toHaveLength(2));
  expect(railCallsTo(m.app, "agent.spawn")).toEqual([spawn, spawn]);
});

it("u8335_a_picked_engine_does_not_outlive_its_start", async () => {
  const m = await mount();
  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toHaveLength(1));
  chord("n");
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toHaveLength(2));
  expect(railCallsTo(m.app, "agent.spawn")).toEqual([{ ...spawn, engine: "second" }, spawn]);
});

it("u8335_each_open_starts_on_automatic", async () => {
  localStorage.setItem("roundup:app-settings", JSON.stringify({ engine: "second", model: "legacy-model" }));
  const m = await mount();
  const menu = await openMenu();
  await waitFor(() => expect(within(menu).getByRole("menuitemradio", { name: "Automatic" }).getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toEqual([spawn]));
});

it("u8335_the_created_workstream_starts_its_door_on_the_picked_engine", async () => {
  const tree: RailNode[] = [];

  const m = await mountRail(tree, [], undefined, undefined, {}, [], undefined, app => {
    app.handlers["models.list"] = () => ({ engines });
    app.handlers["rail.createWorkstream"] = () => door("made", "idle", "idle");
    app.handlers["rail.startDoor"] = () => door("made", "working", "starting");
  });

  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Workstream/ }));
  await waitFor(() => expect(railCallsTo(m.app, "rail.createWorkstream")).toHaveLength(1));
  tree.push(workstream("made"));
  m.app.emit(event({ name: "rail.changed" }));
  await waitFor(() => expect(railCallsTo(m.app, "rail.startDoor")).toEqual([{ id: "made", engine: "second" }]));
});

it("u8335_the_created_mode_restarts_on_the_picked_engine", async () => {
  const tree: RailNode[] = [workstream("w")];

  const m = await mountRail(tree, [], undefined, undefined, {}, [], undefined, app => {
    app.handlers["models.list"] = () => ({ engines });
    app.handlers["agent.createMode"] = ({ prompt }) => {
      const made = mode("made", prompt);

      tree.push(made);

      return made;
    };

    app.handlers["agent.restartMode"] = () => tree.find(node => node.id === "made") ?? mode("made", "go");
  });

  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Mode/ }));
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
  fireEvent.input(await screen.findByRole("textbox", { name: "Name" }), { target: { value: "Review" } });
  fireEvent.input(screen.getByRole("textbox", { name: "First prompt" }), { target: { value: "go" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Mode" }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.createMode")).toHaveLength(1));
  await waitFor(() => expect(railCallsTo(m.app, "agent.restartMode")).toHaveLength(1));
  expect(railCallsTo(m.app, "agent.restartMode")[0]).toMatchObject({ engine: "second" });
});

it("u8335_an_engine_whose_binary_is_missing_shows_it_and_stays_choosable", async () => {
  await mount(engines, app => { app.opencodeBinary = async () => null; });
  const menu = await openMenu();
  const item = await within(menu).findByRole("menuitemradio", { name: /OpenCode/ });
  await waitFor(() => expect(within(menu).getAllByRole("menuitemradio").map(radio => radio.textContent)).toEqual(["Automatic", "Claude Code", "OpenCodeUnavailable"]));
  expect(item.hasAttribute("data-disabled")).toBe(false);
  fireEvent.click(item);
  expect(item.getAttribute("aria-checked")).toBe("true");
});

it("u8335_an_engine_the_app_cannot_check_shows_no_state", async () => {
  await mount([{ id: "third", label: "Other", models: [], efforts: [] }, { id: "fourth", label: "Another", models: [], efforts: [] }]);
  const menu = await openMenu();
  await within(menu).findByRole("menuitemradio", { name: "Other" });
  await settled();
  expect(within(menu).getAllByRole("menuitemradio").map(radio => radio.textContent)).toEqual(["Automatic", "Other", "Another"]);
});

const modeMount = async () => {
  const tree: RailNode[] = [workstream("w")];

  const m = await mountRail(tree, [], undefined, undefined, {}, [], undefined, app => {
    app.handlers["models.list"] = () => ({ engines });
    app.handlers["agent.createMode"] = ({ prompt }) => {
      const made = mode("made", prompt);

      tree.push(made);

      return made;
    };

    app.handlers["agent.restartMode"] = () => tree.find(node => node.id === "made") ?? mode("made", "go");
  });

  return m;
};

const createMode = async (pick: string | null) => {
  const menu = await openMenu();

  if (pick) fireEvent.click(await within(menu).findByRole("menuitemradio", { name: pick }));

  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Mode/ }));
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
};

it("u8337_a_cancelled_dialog_drops_the_picked_engine", async () => {
  const m = await modeMount();
  await createMode("OpenCode");
  fireEvent.click(await screen.findByRole("button", { name: "Close" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await createMode(null);
  fireEvent.input(await screen.findByRole("textbox", { name: "Name" }), { target: { value: "Review" } });
  fireEvent.input(screen.getByRole("textbox", { name: "First prompt" }), { target: { value: "go" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Mode" }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.restartMode")).toHaveLength(1));
  expect(railCallsTo(m.app, "agent.restartMode")[0]).not.toHaveProperty("engine");
});

it("u8337_a_confirmed_dialog_starts_on_the_picked_engine_once", async () => {
  const m = await modeMount();
  await createMode("OpenCode");
  fireEvent.input(await screen.findByRole("textbox", { name: "Name" }), { target: { value: "Review" } });
  fireEvent.input(screen.getByRole("textbox", { name: "First prompt" }), { target: { value: "go" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Mode" }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.restartMode")).toHaveLength(1));
  expect(railCallsTo(m.app, "agent.restartMode")[0]).toMatchObject({ engine: "second" });
  expect(takeStartEngine("agent.restartMode")).toBeUndefined();
});

const statusOf = (on: Record<string, boolean>) => ({
  pick: null, wait: null, read_at: null, sessions: [], counting_since: null,
  engines: Object.entries(on).map(([engine, isOn]) => ({ engine, label: engine, plan: "", installed: true, on: isOn, free: false, limits: [], read_at: null, failed: null, reserved: false, models: [], signed_in: null, install_url: "https://example.com/install" })),
});

it("u11246e_the_create_menu_lists_only_engines_that_are_on", async () => {
  await mount([...engines, { id: "third", label: "Other", models: [], efforts: [] }], app => { app.handlers["engines.status"] = () => statusOf({ first: true, second: false, third: true }); });
  const menu = await openMenu();
  const group = await within(menu).findByRole("group", { name: "Engine" });
  expect(within(group).getAllByRole("menuitemradio").map(item => item.textContent)).toEqual(["Automatic", "Claude Code", "Other"]);
});

it("u11246e_a_create_menu_pick_of_an_engine_that_is_on_still_starts_on_it", async () => {
  const m = await mount(engines, app => { app.handlers["engines.status"] = () => statusOf({ first: true, second: true }); });
  const menu = await openMenu();
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "OpenCode" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.spawn")).toEqual([{ ...spawn, engine: "second" }]));
});

const markOf = (item: HTMLElement) => {
  const mark = item.querySelector(".rail-engine-mark")?.firstElementChild;

  return mark?.tagName === "svg" ? mark.getAttribute("class") ?? "" : `${mark?.getAttribute("src")}${mark?.getAttribute("style")}`;
};

const fourEngines = [
  { id: "claude-code", label: "Claude Code", models: [], efforts: [] },
  { id: "codex", label: "Codex", models: [], efforts: [] },
  { id: "agy", label: "Antigravity", models: [], efforts: [] },
  { id: "opencode", label: "OpenCode", models: [], efforts: [] },
];

it("ei1_each_engine_row_shows_its_own_icon", async () => {
  await mount(fourEngines);
  const menu = await openMenu();
  const mark = async (name: string) => markOf(await within(menu).findByRole("menuitemradio", { name }));
  expect(await mark("Claude Code")).toContain("claude-color");
  expect(await mark("Codex")).toContain("openai");
  expect(await mark("Antigravity")).toContain("antigravity-color");
  expect(await mark("OpenCode")).toContain("opencode");
});

it("ei1_use_the_default_and_an_unknown_engine_show_theirs", async () => {
  await mount([...engines.slice(0, 1), { id: "mystery", label: "Mystery", models: [], efforts: [] }]);
  const menu = await openMenu();
  expect(markOf(await within(menu).findByRole("menuitemradio", { name: "Automatic" }))).toContain("lucide-route");
  expect(markOf(await within(menu).findByRole("menuitemradio", { name: "Mystery" }))).toContain("lucide-terminal");
});

it("ei1_the_icon_adds_no_accessible_name", async () => {
  await mount(fourEngines);
  const menu = await openMenu();
  const items = await within(menu).findAllByRole("menuitemradio");
  expect(items.map(item => item.textContent)).toEqual(["Automatic", "Claude Code", "Codex", "Antigravity", "OpenCode"]);

  for (const item of items) expect(within(item).queryAllByRole("img")).toHaveLength(0);

  expect(menu.querySelector(".rail-engine-mark img")?.getAttribute("draggable")).toBe("false");
});
