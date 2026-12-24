import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { MacLoad } from "@contracts/project/MacLoad";
import type { AgentLoad } from "@contracts/project/AgentLoad";
import { openTabs, path } from "../header/stripFixture";
import { agent } from "../testing/nodes";
import type { FakeApp } from "../testing/fakeApp";
import { clockTime } from "../sharedCopy";
import { copy } from "./copy";

afterEach(() => { cleanup(); vi.useRealTimers(); window.localStorage.clear(); });

const over = (load = 192): MacLoad => ({ load, cores: 16, overloaded: true });

const calm: MacLoad = { load: 4, cores: 16, overloaded: false };

const load = (cores: number): AgentLoad => ({ level: "heavy", cores, top: [], written_bytes_per_sec: 0, fseventsd: null });

const actor = { kind: "user", id: "you", parent: null } as const;

const say = (app: FakeApp, project: string, mac: MacLoad) => app.of(path(project)).emit({ actor, name: "mac.loadChanged", data: mac });

const loaded = (app: FakeApp, project: string, id: string, cores: number) => app.of(path(project)).emit({ actor, name: "agent.resourcesChanged", data: { id, load: load(cores) } });

const plus = () => document.querySelector<HTMLElement>('[data-button="add"]');

const at = (hour: number, minute = 0) => new Date(2026, 5, 10, hour, minute).getTime();

const mark = () => screen.queryByRole("button", { name: copy.overloaded });

const card = async () => {
  const button = mark();

  if (!button) throw new Error("no mark");

  fireEvent.click(button);

  return await screen.findByRole("menu");
};

it("ovl2_one_mark_while_any_daemon_says_overloaded_and_none_when_none_does", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  expect(mark()).toBeNull();
  say(app, "api", calm);
  await waitFor(() => expect(mark()).toBeNull());
  say(app, "api", over());
  say(app, "web", over());
  await waitFor(() => expect(screen.getAllByRole("button", { name: copy.overloaded })).toHaveLength(1));
  say(app, "api", calm);
  expect(mark()).not.toBeNull();
  say(app, "web", calm);
  await waitFor(() => expect(mark()).toBeNull());
});

it("ovl3_the_card_states_the_multiple_and_lists_three_agents_of_all_projects", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x"), agent("a2", "idle", "x")], web: [agent("w1", "idle", "x"), agent("w2", "idle", "x")] });

  say(app, "api", over());
  loaded(app, "api", "a1", 5.2);
  loaded(app, "api", "a2", 0.7);
  loaded(app, "web", "w1", 2.4);
  loaded(app, "web", "w2", 1.1);
  await waitFor(() => expect(mark()).not.toBeNull());

  const menu = await card();

  expect(within(menu).getByText(copy.overloadWhy(12))).toBeTruthy();
  expect(within(menu).getByText(copy.overloadAgents)).toBeTruthy();
  expect(within(menu).getAllByRole("menuitem", { name: /^Go to/ }).map(item => item.getAttribute("aria-label"))).toEqual([
    copy.overloadGo("a1", "api", 5.2), copy.overloadGo("w1", null, 2.4), copy.overloadGo("w2", null, 1.1),
  ]);
});

it("ovl3_with_no_agent_using_much_or_only_fseventsd_it_says_so", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x")], web: [] });

  say(app, "api", over());
  loaded(app, "api", "a1", 0.3);
  await waitFor(() => expect(mark()).not.toBeNull());

  const menu = await card();

  expect(within(menu).getByText(copy.overloadNoAgent)).toBeTruthy();
  expect(within(menu).queryAllByRole("menuitem", { name: /^Go to/ })).toHaveLength(0);
});

it("ovl3_what_shows_does_not_change_while_open_and_a_late_app_reads_agent_loads", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x")], web: [] }, false, undefined, [], preset => { preset.of(path("api")).handlers["agent.loads"] = () => [{ id: "a1", load: load(3.1) }]; });

  expect(app.of(path("api")).calls.filter(call => call.method === "agent.loads")).toEqual([]);
  say(app, "api", over(192));
  await waitFor(() => expect(mark()).not.toBeNull());
  await new Promise(done => setTimeout(done, 20));

  const menu = await card();

  expect(within(menu).getByRole("menuitem", { name: copy.overloadGo("a1", "api", 3.1) })).toBeTruthy();
  say(app, "api", over(320));
  loaded(app, "api", "a1", 0.1);
  expect(within(menu).getByText(copy.overloadWhy(12))).toBeTruthy();
  expect(within(menu).queryByText(copy.overloadWhy(20))).toBeNull();
  expect(within(menu).getByRole("menuitem", { name: copy.overloadGo("a1", "api", 3.1) })).toBeTruthy();
});

it("ovl3_with_no_agent_using_much_or_only_fseventsd_it_says_so_fseventsd_alone", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x")], web: [] });

  say(app, "api", over());
  app.of(path("api")).emit({ actor, name: "agent.resourcesChanged", data: { id: "a1", load: { ...load(0.2), fseventsd: { memory_bytes: 0, cores: 1.5, dirs: [] } } } });
  await waitFor(() => expect(mark()).not.toBeNull());

  const menu = await card();

  expect(within(menu).getByText(copy.overloadNoAgent)).toBeTruthy();
  expect(within(menu).queryAllByRole("menuitem", { name: /^Go to/ })).toHaveLength(0);
});

it("ovl4_pressing_an_agent_opens_it_in_its_own_project_and_the_notice_stays", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x")], web: [agent("w1", "idle", "x")] });

  say(app, "api", over());
  loaded(app, "api", "a1", 2.4);
  loaded(app, "web", "w1", 1.6);
  await waitFor(() => expect(mark()).not.toBeNull());

  const menu = await card();
  const rows = within(menu).getAllByRole("menuitem", { name: /^Go to/ });

  const first = rows[0];

  if (!first) throw new Error("no agent row");

  first.focus();
  fireEvent.keyDown(first, { key: "Enter" });
  await waitFor(() => expect(document.querySelector('[role=treeitem][data-id="a1"]')?.getAttribute("aria-selected")).toBe("true"));
  expect(mark()).not.toBeNull();

  const again = await card();

  fireEvent.click(within(again).getByRole("menuitem", { name: copy.overloadGo("w1", "web", 1.6) }));
  await waitFor(() => expect(screen.getByRole("tab", { name: /^web/ }).getAttribute("aria-selected")).toBe("true"));
  await waitFor(() => expect(document.querySelector('[role=treeitem][data-id="w1"]')?.getAttribute("aria-selected")).toBe("true"));
  expect(mark()).not.toBeNull();
});

const timed = async (start: number) => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
  vi.setSystemTime(start);

  const opened = await openTabs({ api: [], web: [] }, false, Date.now);

  say(opened.app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());

  return opened.app;
};

const choose = async (label: string) => {
  const menu = await card();

  fireEvent.click(within(menu).getByRole("menuitem", { name: new RegExp(label) }));
  await waitFor(() => expect(mark()).toBeNull());
};

const later = (ms: number) => { vi.setSystemTime(Date.now() + ms); vi.advanceTimersByTime(ms); };

it("ovl5_each_dismissal_hides_the_mark_and_ends_as_its_row_says", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
  await choose(copy.overloadUntilClear);
  say(app, "api", calm);
  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
});

it("ovl5_for_1_hour_ends_60_minutes_after_the_card_opened_and_stays_hidden_through_a_clearing", async () => {
  const app = await timed(at(9, 30));
  const menu = await card();
  const hour = within(menu).getByRole("menuitem", { name: new RegExp(copy.overloadHour) });

  expect(hour.textContent).toContain(clockTime.format(at(10, 30)));
  later(10 * 60_000);
  fireEvent.click(hour);
  await waitFor(() => expect(mark()).toBeNull());
  say(app, "api", calm);
  say(app, "api", over());
  later(49 * 60_000);
  expect(mark()).toBeNull();
  later(60_000 + 15_000);
  await waitFor(() => expect(mark()).not.toBeNull());
});

it("ovl5_until_tomorrow_ends_at_the_next_0600_and_returns_by_itself_within_15_s", async () => {
  const app = await timed(at(5, 0));
  const menu = await card();

  expect(within(menu).getByRole("menuitem", { name: new RegExp(copy.overloadMorning) }).textContent).toContain(clockTime.format(at(6, 0)));
  fireEvent.click(within(menu).getByRole("menuitem", { name: new RegExp(copy.overloadMorning) }));
  await waitFor(() => expect(mark()).toBeNull());
  say(app, "api", calm);
  say(app, "api", over());
  later(30 * 60_000);
  expect(mark()).toBeNull();
  later(30 * 60_000 + 15_000);
  await waitFor(() => expect(mark()).not.toBeNull());
});

it("ovl5_until_tomorrow_pressed_at_0600_or_later_ends_at_the_next_day", async () => {
  await timed(at(7, 0));

  const menu = await card();

  expect(within(menu).getByRole("menuitem", { name: new RegExp(copy.overloadMorning) }).textContent).toContain(clockTime.format(new Date(2026, 5, 11, 6).getTime()));
});

it("ovl5_a_dismissal_survives_an_app_restart", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
  await choose(copy.overloadUntilClear);
  cleanup();

  const again = await openTabs({ api: [], web: [] }, true);

  say(again.app, "api", over());
  await new Promise(done => setTimeout(done, 20));
  expect(mark()).toBeNull();
  say(again.app, "api", calm);
  say(again.app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
});

it("ovl5_a_timed_dismissal_survives_an_app_restart", async () => {
  await timed(at(9, 0));
  await choose(copy.overloadHour);
  cleanup();

  const again = await openTabs({ api: [], web: [] }, true, Date.now);

  say(again.app, "api", over());
  await new Promise(done => setTimeout(done, 20));
  expect(mark()).toBeNull();
});

it("ovl6_esc_a_dismissal_and_a_clearing_leave_focus_where_the_scenario_says", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
  await card();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
  expect(document.activeElement).toBe(mark());
  await card();
  fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: new RegExp(copy.overloadUntilClear) }));
  await waitFor(() => expect(mark()).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(plus()));
});

it("ovl6_a_clearing_with_the_card_open_or_the_mark_focused_leaves_focus_on_plus", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
  await card();
  say(app, "api", calm);
  await waitFor(() => expect(mark()).toBeNull());
  expect(screen.queryByRole("menu")).toBeNull();
  await waitFor(() => expect(document.activeElement).toBe(plus()));
  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());

  const focused = mark();

  if (!focused) throw new Error("no mark");

  focused.focus();
  say(app, "api", calm);
  await waitFor(() => expect(mark()).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(plus()));
});

it("ovl7_an_overload_changes_no_badge_queue_toast_or_notification_and_calls_no_agent_method", async () => {
  const { app } = await openTabs({ api: [agent("a1", "idle", "x")], web: [] });
  const before = app.of(path("api")).calls.length;
  const alerts = screen.queryAllByRole("alert").length;

  say(app, "api", over());
  await waitFor(() => expect(mark()).not.toBeNull());
  expect(screen.queryAllByRole("alert")).toHaveLength(alerts);
  expect(screen.queryAllByText(copy.overloaded)).toHaveLength(0);
  expect(app.of(path("api")).calls.slice(before).filter(call => /^(agent|todo|message|terminal)\./.test(call.method)).map(call => call.method)).toEqual(["agent.loads"]);
});
