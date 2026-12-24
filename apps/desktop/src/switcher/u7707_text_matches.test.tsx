import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { Found } from "@contracts/search/Found";
import type { SearchHit } from "@contracts/search/SearchHit";
import type { Todo } from "@contracts/todo/Todo";
import type { Pad } from "@contracts/pad/Pad";
import { RpcError } from "../app/seam";
import { agent, USER, workstream } from "../testing/nodes";
import { field, mountSwitcher, openSwitcher, switcherKey, typeQuery } from "./switcherFixture";

afterEach(() => { vi.useRealTimers(); cleanup(); localStorage.clear(); sessionStorage.clear(); });

const todo = (id: number, title: string): Todo => ({ id, title, body: "", done: false, revision: 1, blockers: [], blocked: false, created_at: 0, updated_at: 0, creator: USER, home: null, owner: null, refs: [], priority: null, pr: null });

const pad = (name: string): Pad => ({ incarnation: `i-${name}`, name, text: "", updated_at: 0, revision: 1, home: null, creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const });

const hit = (kind: SearchHit["kind"], id: string, more: Partial<SearchHit> = {}): SearchHit => ({ kind, id, title: `${kind} ${id}`, snippet: "a snippet", ranges: [], ...more });

const present = <Value,>(value: Value | null | undefined): Value => {
  if (value === null || value === undefined) throw new Error("expected a value");

  return value;
};

const TREE = [workstream("ws", { name: "renew" }), agent("a1", "idle", "idle", { parent: "ws", name: "renew-token" })];

const mount = (answer: (query: string) => Found | Promise<Found>, lists: Parameters<typeof mountSwitcher>[4] = { todos: [todo(1, "renew staging")], pads: [pad("new notes on renewal")] }) =>
  mountSwitcher(null, TREE, [], () => null, lists).then(mounted => {
    mounted.app.handlers["search.find"] = ({ query }) => answer(query);

    return mounted;
  });

// SAFETY: only `search.find` calls are read, and their params are `FindParams`.
const asked = (app: Awaited<ReturnType<typeof mount>>["app"]) => app.calls.filter(call => call.method === "search.find").map(call => (call.params as { query: string }).query);

const values = (): string[] => [...document.querySelectorAll<HTMLElement>('.switcher [role="option"]')].map(row => present(row.dataset.value));

const row = (value: string) => present(document.querySelector<HTMLElement>(`.switcher [data-value="${value}"]`));

const lit = () => document.querySelector<HTMLElement>(".switcher [data-highlighted]")?.dataset.value;

const status = () => document.querySelector('.switcher [role="status"]')?.textContent;

const found = (...hits: SearchHit[]): Found => ({ hits, more: false, loose: false });

const open = async (query: string) => { openSwitcher(); await typeQuery(query); };

it("u7707a_words_follow_every_name_and_repeat_no_row", async () => {
  const pending = Promise.withResolvers<Found>();
  const { app } = await mount(() => pending.promise);

  await open(" renew ");
  const names = values();
  pending.resolve(found(hit("agent", "a1"), hit("todo", "1"), hit("todo", "2"), hit("agent", "old", { removed: true })));
  await waitFor(() => expect(values()).toEqual([...names, "todo:2", "gone:old"]));
  expect(names).toEqual(expect.arrayContaining(["ws", "a1", "todo:1"]));
  expect(asked(app)).toEqual(["renew"]);
});

it("u7707a_one_letter_asks_only_for_unspaced_writing", async () => {
  const { app } = await mount(() => found());

  await open(" r ");
  await typeQuery("検");
  expect(asked(app)).toEqual(["検"]);
});

it("u7707a_hits_that_still_hold_the_longer_query_stay_while_it_is_asked", async () => {
  const pending = Promise.withResolvers<Found>();
  await mount(query => query === "lant" ? found(hit("todo", "5", { snippet: "a lantern" }), hit("todo", "6", { snippet: "a lantana" })) : pending.promise);

  await open("lant");
  await waitFor(() => expect(values()).toEqual(["todo:5", "todo:6"]));
  await typeQuery("lanter");
  expect(values()).toEqual(["todo:5"]);
});

it.each([
  ["pad:stored pad", hit("pad", "stored pad"), connected => expect(connected.padCentre.current()?.name).toBe("stored pad")],
  ["todo:5", hit("todo", "5"), connected => expect(connected.drawer.surface()).toEqual({ kind: "todo", project: "/p" })],
  ["a1", hit("agent", "a1"), connected => expect(connected.rail.selected()).toBe("a1")],
] satisfies [string, SearchHit, (connected: Awaited<ReturnType<typeof mount>>["connected"]) => void][])("u7707b_choosing_%s_opens_it", async (value, answer, check) => {
  const { app, connected } = await mount(() => found(answer), {});

  await open("stored");
  await waitFor(() => expect(values()).toContain(value));
  fireEvent.click(row(value));
  await waitFor(() => { check(connected); });
  expect(field()).toBeNull();
  expect(app.calls.some(call => call.method === "terminal.write")).toBe(false);
});

it("u7707b_a_removed_agent_opens_to_read_and_stays_off_the_rail", async () => {
  const { app, connected } = await mount(() => found(hit("agent", "old", { removed: true, said: 9 })), {});

  app.handlers["search.removedAgent"] = () => ({ name: "Old Hand", ask: "Trace the bay", removed_at: 0 });
  await open("stored");
  await waitFor(() => expect(values()).toEqual(["gone:old"]));
  fireEvent.click(row("gone:old"));
  await waitFor(() => expect(connected.drawer.surface()).toEqual({ kind: "removed-agent", project: "/p" }));
  expect(app.calls.filter(call => call.method === "rail.restore")).toEqual([]);
  expect(connected.rail.selected()).toBeNull();
});

it("u7707c_an_old_reply_is_dropped", async () => {
  const pending = new Map<string, (found: Found) => void>();
  await mount(query => new Promise<Found>(resolve => pending.set(query, resolve)), {});

  await open("sta");
  await typeQuery("stay");
  pending.get("stay")?.(found(hit("pad", "new")));
  await waitFor(() => expect(values()).toEqual(["pad:new"]));
  pending.get("sta")?.(found(hit("pad", "old")));
  await Promise.resolve();
  expect(values()).toEqual(["pad:new"]);
});

it("u7707c_a_reply_keeps_the_highlight_and_the_rows_above_it", async () => {
  const pending = Promise.withResolvers<Found>();
  await mount(() => pending.promise);

  await open("renew");
  const names = values();
  switcherKey("ArrowDown", {}, present(field()));
  const chosen = lit();
  pending.resolve(found(hit("todo", "2")));
  await waitFor(() => expect(values()).toEqual([...names, "todo:2"]));
  expect(chosen).toBe(names[1]);
  expect(lit()).toBe(chosen);
});

const typedAfterRe = async () => {
  const later = Promise.withResolvers<Found>();
  const old = [hit("todo", "5", { snippet: "a renewal", ranges: [{ start: 2, end: 4 }] }), hit("todo", "6", { snippet: "the renewal", ranges: [{ start: 4, end: 6 }] })];
  await mount(query => query === "re" ? found(...old) : later.promise, {});

  await open("re");
  await waitFor(() => expect(values()).toContain("todo:6"));
  await typeQuery("ren");

  return { names: values().filter(value => !value.startsWith("todo:")), reply: () => { later.resolve(found(hit("todo", "6", { snippet: "one renewal", ranges: [{ start: 4, end: 7 }] }), hit("todo", "7"), hit("todo", "5", { snippet: "two renewals", ranges: [{ start: 4, end: 7 }] }))); } };
};

const markedIn = (value: string) => [row(value).querySelector(".switcher-words")?.textContent, ...[...row(value).querySelectorAll("mark")].map(mark => mark.textContent)];

it("u7707c_typed_letter_by_letter_the_last_reply_sets_rows_order_and_marks", async () => {
  const { names, reply } = await typedAfterRe();

  expect(values()).toEqual([...names, "todo:5", "todo:6"]);
  reply();
  await waitFor(() => expect(values()).toEqual([...names, "todo:6", "todo:7", "todo:5"]));
  expect(markedIn("todo:5")).toEqual(["two renewals", "ren"]);
});

it("u7707c_a_moved_highlight_keeps_the_rows_in_place", async () => {
  const { names, reply } = await typedAfterRe();

  switcherKey("ArrowDown", {}, present(field()));
  const chosen = lit();
  reply();
  await waitFor(() => expect(values()).toEqual([...names, "todo:5", "todo:6", "todo:7"]));
  expect(markedIn("todo:5")).toEqual(["two renewals", "ren"]);
  expect(lit()).toBe(chosen);
});

it("u7707c_no_row_is_highlighted_before_the_first_reply", async () => {
  const later = Promise.withResolvers<Found>();
  await mount(query => query === "lant" ? found(hit("todo", "5", { snippet: "a lantern" })) : later.promise);

  await open("lant");
  await waitFor(() => expect(lit()).toBe("todo:5"));
  await typeQuery("lante");
  expect(values()).toEqual(["todo:5"]);
  expect(lit()).toBeUndefined();
  later.resolve(found(hit("todo", "5", { snippet: "a lantern" })));
  await waitFor(() => expect(lit()).toBe("todo:5"));
});

it.each(["altKey", "metaKey"])("u7707c_the_arrows_move_with_%s_down", async modifier => {
  await mount(() => found());

  await open("renew");
  switcherKey("ArrowDown", { [modifier]: true }, present(field()));
  expect(lit()).toBe(values()[1]);
  switcherKey("ArrowUp", { [modifier]: true }, present(field()));
  expect(lit()).toBe(values()[0]);
});

it("u7707c_enter_before_the_reply_opens_the_first_row_that_comes", async () => {
  const pending = Promise.withResolvers<Found>();
  const { connected } = await mount(() => pending.promise, {});

  await open("stored");
  switcherKey("Enter", {}, present(field()));
  expect(field()).not.toBeNull();
  pending.resolve(found(hit("agent", "a1")));
  await waitFor(() => expect(connected.rail.selected()).toBe("a1"));
  expect(field()).toBeNull();
});

it("u7707c_enter_before_the_reply_never_makes_a_workstream", async () => {
  const pending = Promise.withResolvers<Found>();
  const { app } = await mount(() => pending.promise, {});

  await open("zzzz");
  switcherKey("Enter", {}, present(field()));
  pending.resolve({ hits: [], more: false, loose: true });
  await waitFor(() => expect(values()).toEqual(["make"]));
  expect(app.calls.some(call => call.method === "rail.createWorkstream")).toBe(false);
});

it("u7707c_a_failed_search_asks_again_once_and_a_slow_one_says_so", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const reply = Promise.withResolvers<Found>();
  let fail = true;
  const { app } = await mount(() => fail ? Promise.reject(new RpcError(-32603, "index is down")) : reply.promise, {});

  await open("zzzz");
  await vi.advanceTimersByTimeAsync(0);
  expect(values()).toEqual(["retry"]);
  fail = false;
  switcherKey("Enter", {}, present(field()));
  expect(asked(app)).toEqual(["zzzz", "zzzz"]);
  expect(status()).toBe("");
  await vi.advanceTimersByTimeAsync(150);
  expect(status()).not.toBe("");
  reply.resolve(found(hit("todo", "3")));
  await vi.advanceTimersByTimeAsync(0);
  expect(status()).toBe("");
  expect(values()).toEqual(["todo:3"]);
});

it("u7707d_ranges_mark_exactly_the_matched_characters", async () => {
  await mount(() => found(hit("todo", "3", { snippet: "renew 🧭 the token", ranges: [{ start: 0, end: 5 }, { start: 9, end: 12 }] })), {});

  await open("renewal");
  await waitFor(() => expect(values()).toContain("todo:3"));
  expect([...row("todo:3").querySelectorAll("mark")].map(mark => mark.textContent)).toEqual(["renew", "the"]);
});

it("u7707d_a_capped_reply_says_it_is_the_first", async () => {
  await mount(() => ({ ...found(hit("pad", "one")), more: true }), {});

  await open("many");
  await waitFor(() => expect(status()).toMatch(/\d/));
});
