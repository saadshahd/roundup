import { createEffect, createRoot, flush } from "solid-js";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { openDraftProjects } from "../testing/draftProjects";
import { createFakeApp } from "../testing/fakeApp";
import { useConnectedProject, createProjectDrafts } from "./connectedProject";
import * as v from "valibot";
import { afterEach, expect, it, vi } from "vitest";
import { draftStorage, storedValue } from "./storage";

const retained = async <T extends { retained: Promise<unknown> }>(result: T): Promise<T> => { await result.retained;

 return result; };

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

it("u2773e_storage_failure_keeps_memory_distinguishes_missing_from_invalid", () => {
  const storage = storedValue("draft", v.string());
  expect(storage.restore()).toEqual({ status: "missing" });
  localStorage.setItem("draft", "{broken");
  expect(storage.restore()).toEqual({ status: "failed", cause: "invalid" });
  expect(localStorage.getItem("draft")).toBe("{broken");
  expect(storage.read()).toBeNull();
});

it("u3791a_local_write_recovers_once", async () => {
  const storage = storedValue("captured", v.object({ text: v.string() }));
  const write = vi.spyOn(Storage.prototype, "setItem").mockImplementationOnce(() => { throw new Error("temporary"); });
  expect((await storage.write({ text: "  exact 😀\n" }))).toBeNull();
  expect(write.mock.calls).toEqual([["captured", '{"text":"  exact 😀\\n"}'], ["captured", '{"text":"  exact 😀\\n"}']]);
  expect(storage.read()).toEqual({ text: "  exact 😀\n" });
});

it("u3791a_read_recovers_once", () => {
  localStorage.setItem("captured", '"kept"');
  const read = vi.spyOn(Storage.prototype, "getItem").mockImplementationOnce(() => { throw new Error("temporary"); });
  expect(storedValue("captured", v.string()).restore()).toEqual({ status: "restored", value: "kept" });
  expect(read.mock.calls).toEqual([["captured"], ["captured"]]);
});

it("u3791a_local_remove_recovers_once", async () => {
  localStorage.setItem("captured", '"kept"');
  const remove = vi.spyOn(Storage.prototype, "removeItem").mockImplementationOnce(() => { throw new Error("temporary"); });
  expect((await storedValue("captured", v.string()).clear())).toBeNull();
  expect(remove.mock.calls).toEqual([["captured"], ["captured"]]);
  expect(localStorage.getItem("captured")).toBeNull();
});

it("u3791a_storage_last_failure_is_actionable", async () => {
  const storage = storedValue("captured", v.string());
  localStorage.setItem("captured", '"last valid"');
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  const write = vi.spyOn(Storage.prototype, "setItem");

  for (const cause of ["first", "second", "third", "fourth"]) write.mockImplementationOnce(() => { throw new Error(cause); });

  const written = storage.write("new");
  await vi.runAllTimersAsync();
  vi.useRealTimers();
  expect(await written).toBe("fourth");
  expect(write).toHaveBeenCalledTimes(4);
  expect(storage.read()).toBe("last valid");
  expect((await storage.write("new"))).toBeNull();
  expect(storage.read()).toBe("new");
});

it("u2773a_storage_restores_exact_work", async () => {
  const drafts = draftStorage("/project/a");
  const value = { text: " \ne\u0301 😀\n ", choices: ["second", "first"], enabled: false };
  const revision = (await retained(drafts.edit({ surface: "agent", object: "d1", recipient: "agent-a" }, value, { start: 2, end: 5, direction: "backward" }, "ordinary"))).draft;
  const reopened = draftStorage("/project/a");
  expect(reopened.list()).toEqual([{ ...revision, value, status: "draft" }]);
  expect(draftStorage("/project/b").list()).toEqual([]);
  expect(reopened.problem()).toBeNull();
});

const target = { surface: "ask", object: "ask-bar", recipient: "agent-a" };

const edit = async (drafts: ReturnType<typeof draftStorage>, text: string) => (await retained(drafts.edit(target, { text }, null, "ordinary"))).draft;

it.each(["acknowledged", "failed", "unknown"] as const)("u2773b_storage_settlement_preserves_other_revisions_%s", async (outcome) => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, " A\n😀 "));
  expect((await drafts.submit(a.revision))?.draft.value).toEqual({ text: " A\n😀 " });
  const b = (await edit(drafts, " B\ne\u0301 "));
  (await drafts.settle(a.revision, outcome));
  expect(draftStorage("/project/a").list()).toEqual(outcome === "unknown" ? [{ ...a, status: outcome }, b] : [b]);
});

it("u7978c_drafts_no_field_shows_are_dropped", async () => {
  const drafts = draftStorage("/project/a");
  const failed = await edit(drafts, "older failed");
  await drafts.submit(failed.revision);
  await drafts.settle(failed.revision, "failed");
  const newest = await edit(drafts, "newest unsent");
  const retiredOrder = (await retained(drafts.edit({ surface: "orders", object: "n1", recipient: null }, { title: "t", ask: "a", done: "d" }, null, "ordinary"))).draft;
  const foreignName = (await retained(drafts.edit({ surface: "header", object: "/project/b", recipient: null }, { name: "x" }, null, "ordinary"))).draft;
  const other = (await retained(draftStorage("/project/b").edit({ surface: "header", object: "/project/b", recipient: null }, { name: "kept" }, null, "ordinary"))).draft;

  const reopened = draftStorage("/project/a");
  expect(reopened.list()).toEqual([newest]);
  await vi.waitFor(() => {
    const stored = localStorage.getItem("roundup:drafts:/project/a") ?? "";
    expect([failed.revision, retiredOrder.revision, foreignName.revision].filter(revision => stored.includes(revision))).toEqual([]);
    expect(stored).toContain(newest.revision);
  });
  expect(draftStorage("/project/b").list()).toEqual([other]);
});

it("u2773b_storage_discard_consumes_only_selected_revision", async () => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "old"));
  (await drafts.submit(a.revision));
  const b = (await edit(drafts, "new"));
  (await drafts.discard(a.revision));
  (await drafts.settle(a.revision, "failed"));
  expect(draftStorage("/project/a").list()).toEqual([b]);
});

it("u2773b_storage_pending_reopens_as_unknown_without_resubmission", async () => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "maybe accepted"));
  (await drafts.submit(a.revision));
  const reopened = draftStorage("/project/a");
  expect(reopened.list()).toEqual([{ ...a, status: "unknown" }]);
  expect((await reopened.submit(a.revision))).toBeNull();
});

it("u3791a_retention_failure_keeps_revisions", async () => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "stored"));
  (await drafts.submit(a.revision));
  const before = localStorage.getItem("roundup:drafts:/project/a");
  const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("quota"); });
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  const result = drafts.edit(target, { text: " complete\nnew 😀 " }, null, "ordinary");
  await vi.runAllTimersAsync();
  vi.useRealTimers();
  const b = result.draft;
  expect(write).toHaveBeenCalledTimes(4);
  expect(new Set(write.mock.calls.map(call => JSON.stringify(call))).size).toBe(1);
  expect(await result.retained).toEqual({ project: "/project/a", destination: target, revision: b.revision, operation: "retain", cause: "write" });
  expect(drafts.list()).toEqual([{ ...a, status: "pending" }, { ...b, value: { text: " complete\nnew 😀 " } }]);
  expect(localStorage.getItem("roundup:drafts:/project/a")).toBe(before);
  write.mockRestore();
  expect((await drafts.retry())).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([{ ...a, status: "unknown" }, b]);
});

it("u2773e_storage_failure_keeps_memory_for_incompatible_surface", async () => {
  const key = "roundup:drafts:/project/a";
  const seed = draftStorage("/project/a");
  const incompatible = (await retained(seed.edit({ surface: "todos", object: "42", recipient: null }, { title: false }, null, "ordinary"))).draft;
  const independent = (await edit(seed, "independent"));
  const bytes = JSON.stringify({ version: 1, drafts: [incompatible, independent] }, null, 2);
  localStorage.setItem(key, bytes);
  const authority = createProjectDrafts();
  const drafts = authority("/project/a");
  const observations: ReturnType<typeof drafts.problem>[] = [];

  const stop = createRoot((dispose) => {
    for (const [index, consumer] of [drafts, authority("/project/a")].entries()) createEffect(() => consumer.problem(), problem => {
      observations[index] = problem;
    });

    return dispose;
  });

  const failure = { project: "/project/a", destination: incompatible.destination, revision: incompatible.revision, operation: "restore", cause: "invalid" };
  expect(drafts.validate("todos", v.object({ title: v.string() }))).toEqual(failure);
  flush();
  expect(observations).toEqual([failure, failure]);
  const a = (await retained(drafts.edit(incompatible.destination, { title: "submitted" }, null, "ordinary"))).draft;
  expect((await drafts.submit(a.revision))?.problem).toEqual(failure);
  const b = (await retained(drafts.edit(incompatible.destination, { title: "  新 e\u0301 🧭\n", choices: ["b", "a"] }, { start: 2, end: 5, direction: "backward" }, "ordinary"))).draft;
  expect(drafts.problem()).toEqual(failure);
  expect((await drafts.settle(a.revision, "failed"))).toEqual(failure);
  expect((await drafts.discard(a.revision))).toEqual(failure);
  expect((await drafts.retry())).toEqual(failure);
  expect(drafts.problem()).toEqual(failure);
  expect(observations).toEqual([failure, failure]);
  expect(localStorage.getItem(key)).toBe(bytes);
  expect(drafts.list()).toEqual([independent, b]);
  // Repair is external and explicit; retry merges its independent revision.
  const external = { ...independent, revision: "external", value: { text: "repair" } };
  localStorage.setItem(key, JSON.stringify({ version: 1, drafts: [external] }));
  expect((await drafts.retry())).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([external, independent, b]);
  expect(observations).toEqual([null, null]);
  stop();
});

it.each(["before", "after"])("u2773e_storage_failure_keeps_memory_when_repair_has_same_revision_%s_registration", async (timing) => {
  const key = "roundup:drafts:/project/a";
  const seed = draftStorage("/project/a");
  const original = (await retained(seed.edit({ surface: "todos", object: "42", recipient: null }, { title: false }, null, "ordinary"))).draft;
  const drafts = draftStorage("/project/a");

  if (timing === "before") drafts.validate("todos", v.object({ title: v.string() }));
  const repaired = JSON.stringify({ version: 1, drafts: [{ ...original, value: { title: "repaired" } }] });
  localStorage.setItem(key, repaired);

  if (timing === "after") expect(drafts.validate("todos", v.object({ title: v.string() }))).toMatchObject({ operation: "restore", destination: original.destination, revision: original.revision });
  expect((await drafts.retry())?.operation).toBe("restore");
  expect(localStorage.getItem(key)).toBe(repaired);
  expect(drafts.list()).toEqual([original]);
  (await drafts.discard(original.revision));
  expect(localStorage.getItem(key)).toBe(repaired);
  expect((await drafts.retry())).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([]);
});

it.each(["{broken", '{"version":2,"drafts":[]}', '{"version":1,"drafts":[{}]}'])("u2773e_storage_failure_keeps_invalid_records_%s", async (raw) => {
  localStorage.setItem("roundup:drafts:/project/a", raw);
  const drafts = draftStorage("/project/a");
  const b = (await edit(drafts, "newer"));
  expect(drafts.problem()).toEqual({ project: "/project/a", destination: target, revision: b.revision, operation: "restore", cause: "invalid" });
  expect(drafts.list()).toEqual([b]);
  expect((await drafts.retry())?.cause).toBe("invalid");
  expect(localStorage.getItem("roundup:drafts:/project/a")).toBe(raw);
});

it("u2773e_storage_failure_keeps_memory_on_unreadable_restore", async () => {
  const first = draftStorage("/project/a");
  const a = (await edit(first, "stored older"));
  (await first.submit(a.revision));
  const read = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => { throw new Error("unavailable"); });
  const drafts = draftStorage("/project/a");
  expect(drafts.problem()?.cause).toBe("unreadable");
  const b = (await edit(drafts, "in memory"));
  read.mockRestore();
  expect((await drafts.retry())).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([{ ...a, status: "unknown" }, b]);
});

it("u2773e_storage_failure_keeps_memory_at_utf8_bound", async () => {
  const disk = new Map<string, string>();
  vi.spyOn(Storage.prototype, "getItem").mockImplementation((key) => disk.get(key) ?? null);
  vi.spyOn(Storage.prototype, "setItem").mockImplementation((key, value) => { disk.set(key, value); });
  const drafts = draftStorage("/project/a");
  (await edit(drafts, ""));
  const overhead = new TextEncoder().encode(disk.get("roundup:drafts:/project/a")!).length;
  const exact = "😀" + "x".repeat(10 * 1024 * 1024 - overhead - 4);
  const a = (await edit(drafts, exact));
  expect(drafts.problem()).toBeNull();
  expect(new TextEncoder().encode(disk.get("roundup:drafts:/project/a")!).length).toBe(10 * 1024 * 1024);
  const before = disk.get("roundup:drafts:/project/a");
  const b = (await edit(drafts, exact + "x"));
  expect(drafts.problem()?.cause).toBe("capacity");
  expect(drafts.list()).toEqual([b]);
  expect(drafts.list()[0]?.value.text).toBe(exact + "x");
  expect(disk.get("roundup:drafts:/project/a")).toBe(before);
  expect(draftStorage("/project/a").list()).toEqual([a]);
  expect((await drafts.discard(b.revision))).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([]);
});

it("u2773e_credentials_keep_existing_policy", async () => {
  const log = vi.spyOn(console, "log");
  const error = vi.spyOn(console, "error");
  const drafts = draftStorage("/project/a");
  const secret = (await retained(drafts.edit({ ...target, surface: "credential" }, { text: "sentinel-secret-2783" }, null, "credential"))).draft;
  (await drafts.submit(secret.revision));
  (await drafts.settle(secret.revision, "failed"));
  expect(drafts.list()).toEqual([{ ...secret, status: "failed" }]);
  expect(draftStorage("/project/a").list()).toEqual([]);

  for (const sink of [JSON.stringify({ ...localStorage }), JSON.stringify({ ...sessionStorage }), JSON.stringify(log.mock.calls), JSON.stringify(error.mock.calls)]) {
    expect(sink).not.toContain("sentinel-secret-2783");
  }
});

it("u2773a_storage_identity_separates_surface_object_recipient", async () => {
  const drafts = draftStorage("/project/a");
  const destinations = [target, { ...target, surface: "pads" }, { ...target, object: "another" }, { ...target, recipient: "agent-b" }];
  const expected = await Promise.all(destinations.map(async (destination, index) => (await retained(drafts.edit(destination, { text: `exact ${index}` }, null, "ordinary"))).draft));
  const reopened = draftStorage("/project/a").list();
  expect(reopened).toEqual(expected);
  expect(reopened.map((draft) => draft.destination)).toEqual(destinations);
});

it("u2773e_storage_retry_merges_external_records_without_reviving_discard", async () => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "selected discard"));
  const other = draftStorage("/project/a");
  const external = (await retained(other.edit({ ...target, object: "other" }, { text: "external" }, null, "ordinary"))).draft;
  expect((await drafts.discard(a.revision))?.cause).toBe("changed");
  expect((await drafts.retry())).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([external]);
});

it("u2773b_storage_failed_retry_requires_explicit_submit", async () => {
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "failed work"));
  (await drafts.submit(a.revision));
  (await drafts.settle(a.revision, "failed"));
  const reopened = draftStorage("/project/a");
  expect((await reopened.submit(a.revision))).toEqual({ draft: { ...a, status: "pending" }, problem: null });
  expect((await reopened.submit(a.revision))).toBeNull();
});

it("u2773a_storage_restoration_writes_nothing", async () => {
  const first = draftStorage("/project/a");
  const a = (await edit(first, "not authorized to save or send"));
  const write = vi.spyOn(Storage.prototype, "setItem");
  const reopened = draftStorage("/project/a");
  const copy = reopened.list();
  copy[0]!.value.text = "caller mutation";
  expect(reopened.list()).toEqual([a]);
  expect(write).not.toHaveBeenCalled();
});

it.each(["pending", "failed"] as const)("u2773e_storage_bound_counts_%s_revisions_across_surfaces", async (status) => {
  const disk = new Map<string, string>();
  vi.spyOn(Storage.prototype, "getItem").mockImplementation((key) => disk.get(key) ?? null);
  vi.spyOn(Storage.prototype, "setItem").mockImplementation((key, value) => { disk.set(key, value); });
  const drafts = draftStorage("/project/a");
  const a = (await edit(drafts, "a".repeat(6 * 1024 * 1024)));
  (await drafts.submit(a.revision));

  if (status === "failed") (await drafts.settle(a.revision, "failed"));
  const before = disk.get("roundup:drafts:/project/a");
  const b = (await retained(drafts.edit({ ...target, surface: "changes" }, { text: "b".repeat(5 * 1024 * 1024) }, null, "ordinary"))).draft;
  expect(drafts.problem()?.cause).toBe("capacity");
  expect(disk.get("roundup:drafts:/project/a")).toBe(before);
  expect(drafts.list()).toEqual([{ ...a, status }, b]);
  expect((await drafts.discard(a.revision))).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([b]);
});

it("u2773b_storage_late_out_of_order_replies_keep_original_project", async () => {
  const first = draftStorage("/project/a");
  const a = (await edit(first, "first submit"));
  (await first.submit(a.revision));
  const b = (await edit(first, "second submit"));
  (await first.submit(b.revision));
  const current = (await edit(first, "newest"));
  const second = draftStorage("/project/b");
  const elsewhere = (await edit(second, "same named agent in another Project"));
  (await first.settle(b.revision, "acknowledged"));
  (await first.settle(a.revision, "failed"));
  expect(draftStorage("/project/a").list()).toEqual([current]);
  expect(draftStorage("/project/b").list()).toEqual([elsewhere]);
});

// The existing emulator edge runs inside the mounted Project context: consumers
// observe the same public holder that surface owners will use, without a new App seam.
it.each(["pending", "failed", "unknown"] as const)("u2773a_shared_project_restores_exact_work_across_switch_and_connection_replacement_%s", async (status) => {
  const opened = await openDraftProjects();

  try {
    const first = await opened.select(0);
    const a = (await retained(first.drafts.edit(target, { text: " A\ne\u0301 😀 ", choices: ["second", "first"] }, { start: 2, end: 5, direction: "backward" }, "ordinary"))).draft;
    (await first.drafts.submit(a.revision));
    const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("quota"); });
    const b = (await retained(first.drafts.edit(target, { text: " B\n😀 " }, null, "ordinary"))).draft;
    const other = await opened.select(1);
    const elsewhere = (await edit(other.drafts, "other Project"));

    if (status !== "pending") (await first.drafts.settle(a.revision, status));
    const returned = await opened.select(0);
    expect(returned.drafts.list()).toEqual([{ ...a, status }, b]);
    opened.app.exitDaemon({ code: 1 }, opened.paths[0]);
    flush();
    fireEvent.click(screen.getByRole("button", { name: "Reopen" }));
    await waitFor(() => expect(opened.connection(0)).not.toBe(first));
    const replaced = await opened.select(0);
    expect(replaced).not.toBe(first);
    expect(replaced.drafts.list()).toEqual([{ ...a, status }, b]);
    const newer = (await edit(replaced.drafts, "newest"));
    (await first.drafts.settle(a.revision, "acknowledged"));
    expect(replaced.drafts.list()).toEqual([newer]);
    expect(other.drafts.list()).toEqual([elsewhere]);
    const focus = document.activeElement;
    // U6249b: a read the reopened daemon refused is still retrying in the background; the retry of the draft is the only caller counted.
    const calls = () => opened.paths.map((path) => opened.app.of(path!).calls.filter((call) => call.method !== "terminal.snapshot").length);
    const before = calls();
    write.mockRestore();
    expect((await replaced.drafts.retry())).toBeNull();
    expect(draftStorage(replaced.project.path).list()).toEqual([newer]);
    expect(document.activeElement).toBe(focus);
    expect(calls()).toEqual(before);
    const submits = new Set(["ask.send", "terminal.write", "message.send"]);
    expect(opened.paths.flatMap((path) => opened.app.of(path!).calls).filter((call) => submits.has(call.method))).toEqual([]);
  } finally { opened.close(); }
});

it("u2773h_shared_consumers_observe_capacity", async () => {
  const disk = new Map<string, string>();
  vi.spyOn(Storage.prototype, "getItem").mockImplementation((key) => disk.get(key) ?? null);
  vi.spyOn(Storage.prototype, "setItem").mockImplementation((key, value) => { disk.set(key, value); });
  const opened = await openDraftProjects();
  let stop = () => {};

  try {
    const connected = await opened.select(0);
    const authority = opened.authority();
    expect(authority).toBeTruthy();
    const header = authority!(connected.project.path);
    expect(header).toBe(connected.drafts);
    const observations: { records: ReturnType<typeof connected.drafts.list>; problem: ReturnType<typeof connected.drafts.problem> }[] = [];
    createRoot((dispose) => {
      stop = dispose;

      // Independent readers track the same holder, as two mounted surface owners do.
      for (const [index, owner] of [header, connected.drafts].entries()) createEffect(() => ({ records: owner.list(), problem: owner.problem() }), observed => {
        observations[index] = observed;
      });
    });
    const a = (await edit(connected.drafts, "a".repeat(6 * 1024 * 1024)));
    (await connected.drafts.submit(a.revision));
    const before = disk.get(`roundup:drafts:${connected.project.path}`);
    const b = (await retained(connected.drafts.edit({ ...target, surface: "changes" }, { text: "b".repeat(5 * 1024 * 1024) }, null, "ordinary"))).draft;

    for (const observation of observations) {
      expect(observation.records).toEqual([{ ...a, status: "pending" }, b]);
      expect(observation.problem).toEqual({ project: connected.project.path, destination: b.destination, revision: b.revision, operation: "retain", cause: "capacity" });
    }

    expect(disk.get(`roundup:drafts:${connected.project.path}`)).toBe(before);
    (await connected.drafts.discard(a.revision));

    for (const observation of observations) {
      expect(observation.records).toEqual([b]);
      expect(observation.problem).toBeNull();
    }
  } finally { stop(); opened.close(); }
});

it("u2773e_shared_project_credentials_stay_memory_only_across_replacement", async () => {
  const opened = await openDraftProjects();

  try {
    const first = await opened.select(0);
    const secret = (await retained(first.drafts.edit({ ...target, surface: "credential" }, { text: "sentinel-shared-2812" }, null, "credential"))).draft;
    opened.app.exitDaemon({ code: 1 }, opened.paths[0]);
    flush();
    fireEvent.click(screen.getByRole("button", { name: "Reopen" }));
    await waitFor(() => expect(opened.connection(0)).not.toBe(first));
    const replaced = await opened.select(0);
    expect(replaced.drafts.list()).toEqual([secret]);
    expect(draftStorage(replaced.project.path).list()).toEqual([]);
    expect(JSON.stringify(localStorage)).not.toContain("sentinel-shared-2812");
  } finally { opened.close(); }
});

it("u5643a_edit_copies_no_unrelated_payloads", async () => {
  const seed = Array.from({ length: 100 }, (_, index) => ({
    revision: `seed-${index}`, destination: { ...target, object: `object-${index}` },
    value: { text: `payload-${index} 雪 e\u0301`, choices: [`choice-${index}`] },
    selection: null, policy: "ordinary", status: "draft",
  }));

  localStorage.setItem("roundup:drafts:/hundred", JSON.stringify({ version: 1, drafts: seed }));
  const drafts = draftStorage("/hundred");
  const clone = vi.spyOn(globalThis, "structuredClone");
  const changed = drafts.edit(seed[0]!.destination, { text: "replacement 雪" }, null, "ordinary");
  // Observe only synchronous capture/enqueue, before validation or persistence runs.
  const inputs = clone.mock.calls.map(([value]) => JSON.stringify(value)).join("\n");
  clone.mockRestore();
  const copied = seed.slice(1).filter(row => inputs.includes(row.value.text));
  expect(copied).toHaveLength(0);
  expect(await changed.retained).toBeNull();
  expect(draftStorage("/hundred").list()).toEqual([...seed.slice(1), changed.draft]);
});

it("u5643a_keystrokes_while_a_save_runs_cost_one_more_save", async () => {
  const drafts = draftStorage("/project/a");
  const write = vi.spyOn(Storage.prototype, "setItem");
  const first = drafts.edit(target, { text: "a" }, null, "ordinary");
  const typed = ["ab", "abc", "abcd"].map(text => drafts.edit(target, { text }, null, "ordinary"));
  await Promise.all([first.retained, ...typed.map(entry => entry.retained)]);
  expect(write.mock.calls.filter(([key]) => key.startsWith("roundup:drafts:"))).toHaveLength(2);
  expect(draftStorage("/project/a").list().map(draft => draft.value)).toEqual([{ text: "abcd" }]);
});

it("u5643a_submit_waits_for_a_save_holding_the_submitted_text", async () => {
  const drafts = draftStorage("/project/a");
  const typed = ["a", "ab", "abc"].map(text => drafts.edit(target, { text }, null, "ordinary"));
  const submitted = await drafts.submit(typed[2]!.draft.revision);
  expect(submitted?.problem).toBeNull();
  expect(draftStorage("/project/a").list().map(draft => [draft.value, draft.status])).toEqual([[{ text: "abc" }, "unknown"]]);
});

it("u5643a_a_failed_shared_save_reports_each_edit_and_retry_recovers_the_latest", async () => {
  const drafts = draftStorage("/project/a");
  const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("quota"); });
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  const first = drafts.edit(target, { text: "a" }, null, "ordinary");
  const typed = ["ab", "abc"].map(text => drafts.edit(target, { text }, null, "ordinary"));
  await vi.runAllTimersAsync();
  vi.useRealTimers();
  const latest = typed[1]!.draft;
  expect(await first.retained).toMatchObject({ operation: "retain", cause: "write" });
  expect(await typed[0]!.retained).toEqual({ project: "/project/a", destination: target, revision: typed[0]!.draft.revision, operation: "retain", cause: "write" });
  expect(await typed[1]!.retained).toEqual({ project: "/project/a", destination: target, revision: latest.revision, operation: "retain", cause: "write" });
  write.mockRestore();
  expect(await drafts.retry()).toBeNull();
  expect(draftStorage("/project/a").list()).toEqual([latest]);
});

