import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { createRoot, createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail } from "../rail/railFixture";
import { markRenamed, playingCount, RenameMark } from "./RenameShell";
import { createRenaming } from "../state/renaming";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createRowCollection, rowKey } from "./RowCollection";
import { notesFor } from "../changes/notes";
import { COMPARISON } from "../changes/noteHarness";
import { mountControl } from "../changes/harness";
import { storageIdle } from "../state/storage";

afterEach(async () => { cleanup(); await storageIdle(); localStorage.clear(); });

describe("RenameShell", () => {
  it("re8934e_a_removed_key_leaves_no_cache_entry (RenameShell)", async () => {
    expect(playingCount()).toBe(0);
    render(() => <RenameMark object="gone" />);
    markRenamed("gone");
    await waitFor(() => expect(document.querySelector("[data-renamed]")).not.toBeNull());
    expect(playingCount()).toBe(1);
    markRenamed("gone");
    await waitFor(() => expect(playingCount()).toBe(0));
  });
});

describe("rail unconfirmed", () => {
  it("re8934e_a_removed_key_leaves_no_cache_entry (rail)", async () => {
    const mounted = await mountRail([agent("a", "idle", "ready", { name: "Old" })]);
    const rail = mounted.connected.rail;

    rail.keepAsked("a", { kind: "rename", asked: "New", base: "Old" });
    flush();
    expect(rail.pendingOf("a")).not.toBeNull();
    mounted.app.handlers["rail.tree"] = () => [];
    mounted.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
    await rail.settled();
    expect(rail.pendingOf("a")).toBeNull();
  });
});

describe("rail renaming", () => {
  it("re8934e_a_removed_key_leaves_no_cache_entry (renaming)", async () => {
    const tree = [agent("a", "idle", "ready", { name: "Old" })];
    const releases: (() => void)[] = [];
    const app = { rpc: () => new Promise(resolve => { releases.push(() => resolve(null)); }) };
    // SAFETY: the renaming reads only `rpc` from the seam.
    const renaming = createRenaming({ app: app as never, tree: () => tree, draw: () => () => {}, refresh: async () => {}, keepAsked: () => {} });

    expect(renaming.drawn()).toBe(0);
    const first = renaming.rename("a", "First");
    expect(renaming.drawn()).toBe(1);
    const second = renaming.rename("a", "Second");
    expect(renaming.drawn()).toBe(1);
    releases.forEach(release => release());
    await Promise.all([first, second]);
    expect(renaming.drawn()).toBe(0);
  });

  it("re9079_a_failed_refresh_clears_the_drawn_rename_entry", async () => {
    const tree = [agent("a", "idle", "ready", { name: "Old" })];
    const failure = new Error("refresh failed");
    const app = { rpc: async () => null };
    let lifted = 0;

    // SAFETY: the renaming reads only `rpc` from the seam.
    const renaming = createRenaming({
      app: app as never,
      tree: () => tree,
      draw: () => () => { lifted += 1; },
      refresh: () => Promise.reject(failure),
      keepAsked: () => {},
    });

    await expect(renaming.rename("a", "New")).rejects.toBe(failure);
    expect(lifted).toBe(1);
    expect(renaming.drawn()).toBe(0);
  });

  it("re9079_a_failed_refresh_keeps_a_newer_drawn_rename", async () => {
    const tree = [agent("a", "idle", "ready", { name: "Old" })];
    const failure = new Error("refresh failed");
    const releases: (() => void)[] = [];
    const app = { rpc: () => new Promise(resolve => { releases.push(() => resolve(null)); }) };
    let markRefresh!: () => void;
    const refreshEntered = new Promise<void>(resolve => { markRefresh = resolve; });
    let rejectFirst!: (error: Error) => void;
    let refreshes = 0;

    const refresh = () => {
      if (++refreshes === 1) {
        markRefresh();

        return new Promise<void>((_, reject) => { rejectFirst = reject; });
      }

      return Promise.resolve();
    };

    // SAFETY: the renaming reads only `rpc` from the seam.
    const renaming = createRenaming({ app: app as never, tree: () => tree, draw: () => () => {}, refresh, keepAsked: () => {} });
    const first = renaming.rename("a", "First");

    releases.shift()?.();
    await refreshEntered;
    const second = renaming.rename("a", "Second");

    rejectFirst(failure);
    await expect(first).rejects.toBe(failure);
    expect(renaming.drawn()).toBe(1);
    releases.shift()?.();
    await second;
    expect(renaming.drawn()).toBe(0);
  });
});

describe("RowCollection", () => {
  it("re8934e_a_removed_key_leaves_no_cache_entry (RowCollection)", () => {
    const all = [{ value: "a", label: "a" }, { value: "b", label: "b" }];
    const [items, setItems] = createSignal(all);
    const focused: string[] = [];
    const rows = createRoot(() => createRowCollection(items, { onActivate: () => {}, onFocus: value => focused.push(value) }));
    const buttons = new Map<string, HTMLButtonElement>();

    const at = (value: string) => {
      const found = buttons.get(value);

      if (!found) throw new Error(value);

      return found;
    };

    flush();

    for (const { value } of all) {
      const button = document.createElement("button");
      document.body.append(button);
      rows.register(button, value);
      buttons.set(value, button);
    }

    expect(rows.tracked()).toBe(2);
    at("b").remove();
    setItems([{ value: "a", label: "a" }]);
    flush();
    expect(rows.tracked()).toBe(1);
  });

  it("re8934e_inbox_focus_still_moves_after_a_row_leaves", async () => {
    const all = [{ value: "a", label: "a" }, { value: "b", label: "b" }, { value: "c", label: "c" }];
    const [items, setItems] = createSignal(all);
    const rows = createRoot(() => createRowCollection(items, { onActivate: () => {}, onFocus: () => {} }));
    const buttons = new Map<string, HTMLButtonElement>();

    const at = (value: string) => {
      const found = buttons.get(value);

      if (!found) throw new Error(value);

      return found;
    };

    flush();

    for (const { value } of all) {
      const button = document.createElement("button");
      document.body.append(button);
      rows.register(button, value);
      buttons.set(value, button);
    }

    at("b").remove();
    setItems([{ value: "a", label: "a" }, { value: "c", label: "c" }]);
    flush();
    at("a").focus();
    createRoot(() => makeEventListener(document, "keydown", rowKey));
    const down = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    at("a").dispatchEvent(down);
    await Promise.resolve();
    expect(document.activeElement).toBe(buttons.get("c"));
  });
});

describe("notes", () => {
  it("re8934e_a_removed_key_leaves_no_cache_entry (notes)", async () => {
    const { app, connected } = await mountControl();
    const notes = notesFor(app, "/p", connected.drafts);
    const form = { revision: "kept", comparison: COMPARISON, replacing: null, side: "new" as const, start: "1", end: "1", text: "kept", selection: null };

    notes.editForm("plain", form);
    flush();
    expect(notes.form("plain", COMPARISON)).toBeDefined();
    await notes.discardForm("plain", "kept");
    flush();
    expect(notes.form("plain", COMPARISON)).toBeUndefined();
  });
});
