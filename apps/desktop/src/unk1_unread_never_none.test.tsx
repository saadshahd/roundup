import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ConnectedProjectContext, connectProject } from "./state/connectedProject";
import { createFakeApp } from "./testing/fakeApp";
import type { FakeApp } from "./testing/fakeApp";
import { agent } from "./testing/nodes";
import { ToastHost } from "./testing/toastHost";
import { Inbox } from "./inbox/Inbox";
import { Pads } from "./pads/Pads";
import { ReportsPane } from "./reports/ReportsPane";
import { MachinesSettings } from "./settings/MachinesSettings";
import { createExtensionRows } from "./settings/AllExtensions";
import { ExtensionTabs } from "./settings/ExtensionPage";
import { Tabs } from "./ui/Tabs";
import { RpcError } from "./app/seam";
import { connectEvents } from "./app/events";
import { createRailState } from "./state/rail";
import { ChooseProject } from "./window/FirstRun";
import { copy as firstRunCopy } from "./window/copy";
import { menuBarCopy } from "./window/copy";
import { openTabs, path, renderTabs } from "./header/stripFixture";
import { mountCentre } from "./testing/centreFixture";
import { mountRail, rowOf } from "./rail/railFixture";
import { event } from "./testing/nodes";
import { Rail } from "./rail/Rail";
import { copy as railCopy } from "./rail/copy";
import { copy as settingsCopy } from "./settings/copy";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RpcMethodName } from "@contracts/methods";
import type { JSX } from "@solidjs/web";
import type { ConnectedProject } from "./state/connectedProject";

afterEach(cleanup);

const unanswered = () => new Promise<never>(() => {});

const cases: [string, RpcMethodName, (c: ConnectedProject, app: ReturnType<typeof createFakeApp>) => JSX.Element, RegExp][] = [
  ["inbox", "todo.list", () => <Inbox />, /Nothing needs you/],
  ["pads", "pad.list", () => <Pads />, /No Pads yet/],
  ["reports", "feedback.drafts", () => <ReportsPane agent="a" />, /No reports drafted/],
  ["machines", "machine.list", (_c, app) => <MachinesSettings app={app} project={() => "/p"} />, /Not connected/],
  ["extensions", "extension.list", c => {
    const e = createExtensionRows(() => c);

    return <Tabs.Root><Tabs.List><ExtensionTabs entries={e.entries()} project="p" /></Tabs.List></Tabs.Root>;
  }, /\(0\)/],
];

const failing = (): never => { throw new Error("read failed"); };

const emptyOf = (): never[] => [];

type Reply = () => Promise<never> | never[];

const mountLine = async (method: RpcMethodName, handler: Reply, screenOf: (c: ConnectedProject, app: ReturnType<typeof createFakeApp>) => JSX.Element) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "go", { name: "alpha" })];
  app.handlers["terminal.list"] = () => [];
  app.handlers["pad.list"] = () => [];
  app.handlers["pad.archived"] = () => [];
  app.handlers["todo.unread"] = () => [];
  app.handlers["todo.list"] = () => [];
  app.handlers["machine.sshHosts"] = () => [];
  Object.assign(app.handlers, { [method]: handler });
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  render(() => <ToastHost><ConnectedProjectContext value={connected}>{screenOf(connected, app)}</ConnectedProjectContext></ToastHost>);
  await new Promise(done => setTimeout(done, 300));

  return app;
};

it.each(cases)("unk1_%s_says_nothing_false_while_%s_is_pending", async (_name, method, screenOf, wrong) => {
  const app = await mountLine(method, unanswered, screenOf);
  expect(app.calls.some(call => call.method === method)).toBe(true);
  expect(screen.queryAllByText(wrong).map(e => e.textContent)).toEqual([]);
});

it.each(cases)("unk1_%s_says_nothing_false_after_%s_fails", async (_name, method, screenOf, wrong) => {
  const app = await mountLine(method, failing, screenOf);
  expect(app.calls.some(call => call.method === method)).toBe(true);
  expect(screen.queryAllByText(wrong).map(e => e.textContent)).toEqual([]);
});

it.each(cases.filter(([name]) => name !== "machines"))("unk1_%s_shows_its_text_when_%s_succeeds_empty", async (_name, method, screenOf, wrong) => {
  await mountLine(method, emptyOf, screenOf);
  await waitFor(() => expect(screen.queryAllByText(wrong).length).toBeGreaterThan(0));
});

const thisComputerState = () => within(screen.getByRole("list", { name: settingsCopy.settingsMachines })).getAllByRole("listitem")[0]?.querySelector(".settings-machine-state")?.getAttribute("data-state");

it.each([["while_machine.list_is_pending", unanswered], ["after_machine.list_fails", failing]] as const)("unk1_machines_this_computer_has_no_state_%s", async (_when, reply) => {
  await mountLine("machine.list", reply, (_c, app) => <MachinesSettings app={app} project={() => "/p"} />);
  expect(thisComputerState()).toBeNull();
});

it("unk1_machines_shows_its_text_when_machine.list_says_the_core_is_missing", async () => {
  await mountLine("machine.list", () => Promise.reject(new RpcError(-32603, "core_missing: x")), (_c, app) => <MachinesSettings app={app} project={() => "/p"} />);
  await waitFor(() => expect(screen.queryAllByText(/Not connected/).length).toBeGreaterThan(0));
  expect(thisComputerState()).toBe("offline");
});

const menuLabels = (app: ReturnType<typeof renderTabs>["app"]) => (app.menuBar?.entries ?? []).map(entry => entry.label);

it("unk1_menu_bar_says_nothing_false_while_rail.tree_is_pending", async () => {
  const { promise, resolve } = Promise.withResolvers<RailNode[]>();
  const { app } = renderTabs({ api: [] }, false, () => 0, [], fake => { fake.of(path("api")).handlers["rail.tree"] = () => promise; });
  await waitFor(() => expect(menuLabels(app)).toContain(menuBarCopy.open));
  await new Promise(done => setTimeout(done, 300));
  expect(app.of(path("api")).calls.some(call => call.method === "rail.tree")).toBe(true);
  expect(menuLabels(app)).not.toContain(menuBarCopy.empty);
  resolve([]);
  await waitFor(() => expect(menuLabels(app)).toContain(menuBarCopy.empty));
});

it("unk1_menu_bar_says_nothing_false_after_rail.tree_fails", async () => {
  const { app } = await openTabs({ api: [] }, false, undefined, [], fake => { fake.of(path("api")).handlers["rail.tree"] = failing; });
  expect(menuLabels(app)).toContain(menuBarCopy.open);
  expect(menuLabels(app)).not.toContain(menuBarCopy.empty);
});

it("unk1_menu_bar_says_nothing_false_after_the_daemon_is_gone", async () => {
  const { app } = await openTabs({ api: [] });
  await waitFor(() => expect(menuLabels(app)).toContain(menuBarCopy.empty));
  app.exitDaemon({ code: null }, path("api"));
  await waitFor(() => expect(menuLabels(app)).not.toContain(menuBarCopy.empty));
});

it("unk1_menu_bar_shows_its_text_when_rail.tree_succeeds_empty", async () => {
  const { app } = renderTabs({ api: [] });
  await waitFor(() => expect(menuLabels(app)).toContain(menuBarCopy.empty));
});

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const panelLine = async (read: (app: FakeApp) => void) => {
  await mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["action.list"] = () => []; read(app); } });
  await new Promise(done => setTimeout(done, 300));
};

const beforeShow = () => screen.queryAllByText("This Extension has not shown a panel yet.");

it("unk1_panel_says_nothing_false_while_panel.read_is_pending", async () => {
  await panelLine(app => { app.handlers["panel.read"] = unanswered; });
  expect(beforeShow()).toEqual([]);
});

it("unk1_panel_says_nothing_false_after_panel.read_fails", async () => {
  await panelLine(app => { app.handlers["panel.read"] = failing; });
  expect(beforeShow()).toEqual([]);
});

it("unk1_panel_shows_its_text_when_panel.read_succeeds_empty", async () => {
  await panelLine(app => { app.handlers["panel.read"] = () => ({ dir: "/hum" }); });
  await waitFor(() => expect(beforeShow().length).toBeGreaterThan(0));
});

const phoneMenu = async (hidden: () => Promise<never> | string[]) => {
  const mounted = await mountRail([agent("a", "working", "go", { name: "alpha" })], [], () => null, () => false, {}, [], { name: "p", path: "/p" }, app => {
    app.handlers["phone.looking"] = () => [];
    app.handlers["phone.hidden"] = hidden;
  });

  await new Promise(done => setTimeout(done, 300));
  fireEvent.contextMenu(rowOf("alpha"), { clientX: 1, clientY: 1 });

  return mounted.app.shownMenus.at(-1)?.items.flatMap(item => [item.label, ...(item.children ?? []).map(child => child.label)]) ?? [];
};

it("unk1_rail_menu_phone_access_says_nothing_false_while_phone.hidden_is_pending", async () => {
  const labels = await phoneMenu(unanswered);
  expect(labels.length).toBeGreaterThan(0);
  expect(labels).not.toContain(railCopy.phoneAccess);
});

it("unk1_rail_menu_phone_access_says_nothing_false_after_phone.hidden_fails", async () => {
  const labels = await phoneMenu(failing);
  expect(labels.length).toBeGreaterThan(0);
  expect(labels).not.toContain(railCopy.phoneAccess);
});

it("unk1_rail_menu_phone_access_shows_its_text_when_phone.hidden_succeeds_empty", async () => {
  expect(await phoneMenu(() => [])).toContain(railCopy.phoneAccess);
});

const emptyRail = async (tree: () => Promise<never> | RailNode[], settle?: (app: ReturnType<typeof createFakeApp>) => void) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = tree;
  app.handlers["terminal.list"] = () => [];
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  render(() => <ToastHost><ConnectedProjectContext value={connected}><Rail /></ConnectedProjectContext></ToastHost>);
  settle?.(app);
  await new Promise(done => setTimeout(done, 300));

  return screen.queryAllByRole("group", { name: "No Agents yet" });
};

it("unk1_rail_says_nothing_false_while_rail_tree_is_pending", async () => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [];
  app.handlers["terminal.list"] = () => [];
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  app.handlers["rail.tree"] = unanswered;
  const events = await connectEvents(app);
  render(() => <ToastHost><ConnectedProjectContext value={{ ...connected, rail: createRailState(app, events) }}><Rail /></ConnectedProjectContext></ToastHost>);
  await new Promise(done => setTimeout(done, 300));
  expect(screen.queryAllByRole("group", { name: "No Agents yet" })).toEqual([]);
});

it("unk1_rail_says_nothing_false_after_rail.tree_fails_and_a_terminal_event_clears_the_failure", async () => {
  expect(await emptyRail(failing, app => app.emit(event({ name: "terminal.changed" })))).toEqual([]);
});

it("unk1_rail_shows_its_text_when_rail.tree_succeeds_empty", async () => {
  expect((await emptyRail(() => [])).length).toBeGreaterThan(0);
});

const firstRun = async (setup: (app: ReturnType<typeof createFakeApp>) => void) => {
  const app = createFakeApp();
  setup(app);
  render(() => <ToastHost><ChooseProject app={app} failure={null} onOpen={() => {}} onChoose={() => {}} /></ToastHost>);
  await new Promise(done => setTimeout(done, 300));
};

const firstRunText = (text: string) => screen.queryAllByText(text);

it("unk1_first_run_says_nothing_false_after_the_check_fails", async () => {
  await firstRun(app => {
    app.claudeBinary = () => Promise.reject(new Error("failed"));
    app.updates = () => Promise.reject(new Error("failed"));
    app.ghStatus = () => Promise.reject(new Error("failed"));
  });
  expect(firstRunText(firstRunCopy.notFound)).toEqual([]);
  expect(firstRunText(firstRunCopy.ghNotSignedIn)).toEqual([]);
});

it("unk1_first_run_says_nothing_false_while_claudeBinary_is_pending", async () => {
  await firstRun(app => { app.claudeBinary = unanswered; });
  expect(firstRunText(firstRunCopy.notFound)).toEqual([]);
});

it("unk1_first_run_shows_its_text_when_the_check_succeeds_empty", async () => {
  await firstRun(app => {
    app.claudeBinary = async () => null;
    app.updateFacts = { roundup: null, core: null };
    app.ghStatus = async () => ({ signedIn: false });
  });
  expect(firstRunText(firstRunCopy.notFound).length).toBe(2);
  expect(firstRunText(firstRunCopy.ghNotSignedIn).length).toBe(1);
});
