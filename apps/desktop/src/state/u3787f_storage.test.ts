import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { flush } from "solid-js";
import { storageCopy } from "./copy";
import { storageCopy as appStorageCopy } from "../app/copy";
import * as v from "valibot";
import { initializeStorage, storedValue, draftStorage, storageProblems, useBrowserStorage } from "./storage";
// The production composition tree registers each existing family parser.
import "../App";

// Exercise the official JS plugin through its IPC seam; real native durability/reopen
// is asserted by s2297a's store_durability observers, not by this IPC adapter.
const disk = new Map<string, unknown>();

const cache = new Map<string, unknown>();

const save = vi.fn<() => Promise<void>>();

const native = { disk, cache, save };

const logged: string[] = [];

const loads = vi.fn();

/** Every try of a save, quiet retries included, fails with this cause. */
const failEverySave = (cause: string) => save.mockImplementation(async () => { throw new Error(cause); });

const landEverySave = () => save.mockImplementation(async () => { for (const [key, value] of cache) disk.set(key, structuredClone(value)); });

beforeEach(() => {
  landEverySave();
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke: async (command: string, args: { key: string; value: unknown; message: string }) => {
    if (command === "plugin:window-bar|webview_data_path") return "/isolated/WebKit/roundup/WebsiteData";

    if (command === "plugin:resources|close") return;

    if (command === "plugin:store|load") {
      loads();
      cache.clear();

      for (const [key, value] of disk) cache.set(key, structuredClone(value));

      return 1;
    }

    if (command === "plugin:store|entries") return [...cache];

    if (command === "plugin:store|set") { cache.set(args.key, structuredClone(args.value));

 return; }

    if (command === "plugin:store|save") return save();

    if (command === "plugin:log|log") { logged.push(args.message);

 return; }

    throw new Error(`Unexpected native command: ${command}`);
  } });
});

afterEach(() => { localStorage.clear(); disk.clear(); cache.clear(); logged.length = 0; loads.mockClear(); landEverySave(); vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); useBrowserStorage(window.localStorage); });

it("n5467b_old_browser_storage_is_refused", async () => {
  localStorage.setItem("roundup:unknown-retired-family", "{invalid sentinel");
  const read = vi.spyOn(Storage.prototype, "getItem");
  const remove = vi.spyOn(Storage.prototype, "removeItem");
  const write = vi.spyOn(Storage.prototype, "setItem");
  const before = [...disk];

  for (let attempt = 0; attempt < 2; attempt++) {
    const failure = await initializeStorage();
    expect(failure?.message).toContain("incompatible");
    expect(failure?.message).toContain("/isolated/WebKit/roundup/WebsiteData");
    expect(failure?.message).toContain("Delete it to start fresh");
    expect(storedValue("roundup:open-tab", v.string()).restore()).toEqual({ status: "failed", cause: "unreadable" });
  }

  expect(read).not.toHaveBeenCalled();
  expect(remove).not.toHaveBeenCalled();
  expect(write).not.toHaveBeenCalled();
  expect(save).not.toHaveBeenCalled();
  expect(cache.size).toBe(0);
  expect([...disk]).toEqual(before);
  // Simulate the user's manual removal, then the unchanged fresh/current path.
  localStorage.clear();
  expect(await initializeStorage()).toBeNull();
  const value = storedValue("roundup:open-tab", v.string());
  expect(await value.write("/current/雪")).toBeNull();
  expect(await initializeStorage()).toBeNull();
  expect(value.read()).toBe("/current/雪");
});

it("u3787f_store_acknowledgement_waits_for_commit_and_retry_keeps_newer_memory", async () => {
  expect(await initializeStorage()).toBeNull();
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  let release = () => {};

  let started = () => {};

  const saving = new Promise<void>(resolve => { started = resolve; });
  save.mockImplementationOnce(async () => { started(); await new Promise<void>(resolve => { release = resolve; }); throw new Error("read back work.json: permission denied"); });
  const drafts = draftStorage("/original");
  const destination = { surface: "ask", object: "original-question", recipient: "original-agent" };
  const older = drafts.edit(destination, { text: " old 雪 " }, null, "ordinary");
  let acknowledged = false;
  void older.retained.then(() => { acknowledged = true; });
  await saving;
  expect(acknowledged).toBe(false);
  const newer = drafts.edit(destination, { text: " newer e\u0301 😀\n " }, null, "ordinary");
  flush();
  expect(drafts.list()).toEqual([newer.draft]);

  // The older save's quiet retries fail too; the newer save lands.
  for (let retry = 0; retry < 3; retry++) save.mockRejectedValueOnce(new Error("read back work.json: permission denied"));
  release();
  await vi.runAllTimersAsync();
  expect(await older.retained).toMatchObject({ operation: "retain", cause: "write" });
  expect(await newer.retained).toBeNull();
  expect(await drafts.retry()).toBeNull();
  flush();
  expect(draftStorage("/original").list()).toEqual([newer.draft]);
  expect(storageProblems()).toEqual([]);
  expect(localStorage.length).toBe(0);
});

it("u3787f_retry_never_rebases_an_older_write", async () => {
  const key = "roundup:open-tab";
  disk.set(key, { version: 1, value: "/committed/base" });
  expect(await initializeStorage()).toBeNull();
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  failEverySave("save reply lost");
  const older = storedValue(key, v.string()).write("/older/pending");
  await vi.runAllTimersAsync();
  expect(await older).toBe("save reply lost");
  landEverySave();
  disk.set(key, { version: 1, value: "/newer/committed" });

  for (let attempt = 0; attempt < 2; attempt++) {
    expect(await storageProblems()[0]!.retry()).toBe(storageCopy.changed);
    expect(disk.get(key)).toEqual({ version: 1, value: "/newer/committed" });
  }
});


it("n5467c_current_native_records_reopen_with_exact_identity", async () => {
  const draft = { revision: "original-revision", destination: { surface: "ask", object: "question-original", recipient: "agent-original" }, value: { text: " e\u0301\n雪 😀 " }, selection: { start: 1, end: 3, direction: "backward" }, status: "pending", policy: "ordinary" };

  const families = new Map<string, unknown>([
    ["roundup:open-tab", "/original/雪"],
    ["roundup:unseen:/original/雪", { "agent-original": "12345678901234567890" }],
    ["roundup:drafts:/original/雪", { version: 1, drafts: [draft] }],
    ["roundup:import:/original/雪", { open: true, period: "week", selected: [{ source: "original-source", revision: "original-version", title: " 雪 " }] }],
    ["roundup:rail:/original/雪", { selected: "agent-original", collapsed: ["home-original"] }],
    ["roundup:app-settings", { fontFamily: "Original font", mode: "dark" }],
    ["roundup:viewer", { rail: 301, shelf: 411, frame: { open: false, maximised: true, tab: "pads" } }],
  ]);

  for (const [key, value] of families) disk.set(key, { version: 1, value });
  expect(await initializeStorage()).toBeNull();
  expect(await initializeStorage()).toBeNull();

  for (const [key, value] of families) {
    expect(native.disk.get(key)).toEqual({ version: 1, value });
    expect(storedValue(key, v.unknown()).read()).toEqual(value);
    expect(localStorage.getItem(key)).toBeNull();
  }
});

it.each(["selection", "submit", "failed", "unknown"] as const)("u5643a_a_waiting_save_holds_the_records_current_when_it_starts_%s", async (operation) => {
  expect(await initializeStorage()).toBeNull();
  const drafts = draftStorage("/queued");
  const destination = { surface: "ask", object: "original", recipient: "agent-original" };
  const edited = drafts.edit(destination, { text: " exact e\u0301 雪 " }, null, "ordinary");
  await edited.retained;
  const revision = edited.draft.revision;
  const status = operation === "failed" || operation === "unknown" ? "pending" : "draft";

  if (status === "pending") await drafts.submit(revision);
  let release!: () => void;
  let started!: () => void;
  const saving = new Promise<void>(resolve => { started = resolve; });
  save.mockImplementationOnce(async () => {
    started();
    await new Promise<void>(resolve => { release = resolve; });

    for (const [key, value] of cache) disk.set(key, structuredClone(value));
  });
  const blocker = drafts.edit({ ...destination, object: "blocker" }, { text: "blocker" }, null, "ordinary");
  await saving;
  const firstSelection = { start: 1, end: 3, direction: "backward" as const };
  const queued = drafts.setSelection(revision, firstSelection);

  const later = operation === "selection" ? drafts.setSelection(revision, { start: 4, end: 4, direction: "none" })
    : operation === "submit" ? drafts.submit(revision) : drafts.settle(revision, operation);

  const snapshots: unknown[] = [];
  save.mockImplementation(async () => {
    snapshots.push(structuredClone(cache.get("roundup:drafts:/queued")));

    for (const [key, value] of cache) disk.set(key, structuredClone(value));
  });
  release();
  await blocker.retained;
  expect(await queued).toBeNull();
  await later;
  expect(snapshots).toHaveLength(1);
  const expected: typeof edited.draft = { ...edited.draft, selection: firstSelection, status: operation === "submit" ? "pending" : status };

  if (operation === "selection") expected.selection = { start: 4, end: 4, direction: "none" };
  expect(snapshots[0]).toMatchObject({ value: { drafts: [{ ...expected, status: operation === "failed" || operation === "unknown" ? operation : expected.status }, blocker.draft] } });
});

it("u5643a_a_shared_failed_save_names_each_callers_revision", async () => {
  expect(await initializeStorage()).toBeNull();
  const drafts = draftStorage("/shared-failure");
  const x = drafts.edit({ surface: "ask", object: "x", recipient: "agent-x" }, { text: "x" }, null, "ordinary");
  await x.retained;
  let release!: () => void;
  let started!: () => void;
  const saving = new Promise<void>(resolve => { started = resolve; });
  save.mockImplementationOnce(async () => {
    started();
    await new Promise<void>(resolve => { release = resolve; });
  });
  const blocker = drafts.edit({ surface: "ask", object: "blocker", recipient: "agent-blocker" }, { text: "blocker" }, null, "ordinary");
  await saving;
  failEverySave("write refused");
  const submitted = drafts.submit(x.draft.revision);
  const y = drafts.edit({ surface: "ask", object: "y", recipient: "agent-y" }, { text: "y" }, null, "ordinary");
  release();
  await blocker.retained;
  expect((await submitted)?.problem).toMatchObject({ operation: "retain", cause: "write", revision: x.draft.revision });
  expect(await y.retained).toMatchObject({ operation: "retain", cause: "write", revision: y.draft.revision });
});

const eperm = "stage save of store /Users/someone/Library/Application Support/dev.roundup.app/work.json: Operation not permitted (os error 1) at path /Users/someone/Library/Application Support/dev.roundup.app/.tmpXXXX";

it("u8909a_a_save_the_quiet_retry_heals_shows_nothing", async () => {
  expect(await initializeStorage()).toBeNull();
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  save.mockRejectedValueOnce(new Error(eperm));
  const written = storedValue("roundup:open-tab", v.string()).write("/healed");
  await vi.runAllTimersAsync();
  expect(await written).toBeNull();
  expect(disk.get("roundup:open-tab")).toEqual({ version: 1, value: "/healed" });
  expect(storageProblems()).toEqual([]);
  expect(logged).toEqual([]);
});

it("u8909b_a_save_that_fails_every_try_shows_one_plain_toast_and_logs_the_cause", async () => {
  expect(await initializeStorage()).toBeNull();
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  failEverySave(eperm);
  const written = storedValue("roundup:dismissed:/project", v.unknown()).write(["a"]);
  await vi.runAllTimersAsync();
  expect(await written).toBe(eperm);
  expect(save).toHaveBeenCalledTimes(4);
  expect(storageProblems()).toHaveLength(1);
  const toast = appStorageCopy.failure(storageProblems());
  expect(toast).toContain("dismissed items");
  expect(toast).not.toMatch(/\/|os error|saved work/i);
  expect(logged).toEqual([expect.stringContaining(eperm)]);
  landEverySave();
  expect(await storedValue("roundup:dismissed:/project", v.unknown()).write(["a", "b"])).toBeNull();
  expect(storageProblems()).toEqual([]);
});

it("u8909c_saves_of_one_key_queued_on_the_same_read_are_no_conflict", async () => {
  expect(await initializeStorage()).toBeNull();
  const value = storedValue("roundup:open-tab", v.string());
  const base = value.read();
  const first = value.write("/first", base);
  const second = value.write("/second", base);
  expect(await first).toBeNull();
  expect(await second).toBeNull();
  expect(disk.get("roundup:open-tab")).toEqual({ version: 1, value: "/second" });
});

it("u8909c_drafts_after_a_save_that_landed_but_failed_save_again", async () => {
  expect(await initializeStorage()).toBeNull();
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  save.mockImplementation(async () => {
    for (const [key, value] of cache) disk.set(key, structuredClone(value));
    throw new Error("read back work.json: Operation not permitted (os error 1)");
  });
  const drafts = draftStorage("/landed");
  const destination = { surface: "ask", object: "question", recipient: null };
  const failed = drafts.edit(destination, { text: "first" }, null, "ordinary");
  await vi.runAllTimersAsync();
  expect(await failed.retained).toMatchObject({ cause: "write" });
  landEverySave();
  const next = drafts.edit(destination, { text: "second" }, null, "ordinary");
  expect(await next.retained).toBeNull();
  expect(storageProblems()).toEqual([]);
});

it("u8909d_a_save_reads_no_file", async () => {
  expect(await initializeStorage()).toBeNull();
  loads.mockClear();
  const value = storedValue("roundup:open-tab", v.string());
  expect(await value.write("/one")).toBeNull();
  expect(await value.write("/two", "/one")).toBeNull();
  expect(await draftStorage("/no-read").edit({ surface: "ask", object: "q", recipient: null }, { text: "t" }, null, "ordinary").retained).toBeNull();
  expect(loads).not.toHaveBeenCalled();
  expect(save).toHaveBeenCalledTimes(3);
});
