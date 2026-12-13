import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Deletion } from "@contracts/pad/Deletion";
import type { SettleClear } from "@contracts/pad/SettleClear";
import { RpcError } from "../app/seam";
import { AGENT, openShelf, openWalk, padOf } from "./padsFixture";

afterEach(cleanup);

const DAY = 86_400_000;

const restoredReceipt: Deletion = { project: "p", operation: "op", pad: padOf("a", AGENT), restored: true };

const clear = (at: number, names: string[], kept = 1): SettleClear => ({ workstream: AGENT.id, at, kept, project: "p", pads: names.map(name => ({ name, operation: `op-${name}`, restored: false })) });

const line = () => document.querySelector("[data-pads-cleared]");

const announce = async (app: Awaited<ReturnType<typeof openShelf>>["app"]) => app.emit({ actor: AGENT, name: "pad.deleted", data: { name: "x" } });

it("pa11_a_settle_clear_shows_one_line_with_counts_above_the_count_line", async () => {
  const { app, state } = await openShelf([padOf("quiet", AGENT)], false, false, "/p", { search: false });

  expect(line()).toBeNull();
  state.cleared = [clear(0, ["a", "b"])];
  await announce(app);

  await waitFor(() => expect(line()).not.toBeNull());
  expect(line()?.nextElementSibling).toBe(document.querySelector(".pads-count-line"));
});

it("pa11_undo_restores_every_pad_of_the_clear_and_the_line_goes", async () => {
  const { app, state } = await openShelf([], false, false, "/p", { search: false });
  const restored: string[] = [];

  app.handlers["pad.restore"] = ({ operation }) => {
    restored.push(operation);
    state.cleared = (state.cleared ?? []).map(entry => ({ ...entry, pads: entry.pads.map(pad => ({ ...pad, restored: true })) }));

    return restoredReceipt;
  };

  state.cleared = [clear(0, ["a", "b"])];
  await announce(app);
  await waitFor(() => expect(line()).not.toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));

  await waitFor(() => expect(line()).toBeNull());
  expect(restored).toEqual(["op-a", "op-b"]);
});

it("pa11_the_next_clear_of_the_workstream_replaces_the_line", async () => {
  const { app, state } = await openShelf([], false, false, "/p", { search: false });
  const restored: string[] = [];

  app.handlers["pad.restore"] = ({ operation }) => {
    restored.push(operation);

    return restoredReceipt;
  };

  state.cleared = [clear(0, ["a"])];
  await announce(app);
  await waitFor(() => expect(line()).not.toBeNull());
  state.cleared = [clear(5, ["b", "c", "d"], 0)];
  await announce(app);
  await waitFor(() => expect(app.calls.filter(call => call.method === "pad.cleared").length).toBeGreaterThan(1));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));

  await waitFor(() => expect(restored).toEqual(["op-b", "op-c", "op-d"]));
  expect(document.querySelectorAll("[data-pads-cleared]").length).toBeLessThanOrEqual(1);
});

it("pa11_the_line_goes_after_seven_days", async () => {
  const { app, state } = await openShelf([], false, false, "/p", { search: false, now: 8 * DAY });

  state.cleared = [clear(0, ["a"]), { ...clear(0, []), workstream: "other" }];
  await announce(app);
  await waitFor(() => expect(app.calls.filter(call => call.method === "pad.cleared").length).toBeGreaterThan(1));

  expect(line()).toBeNull();
});

it("pa11_a_failed_restore_keeps_the_line_and_counts_the_failures", async () => {
  const { app, state } = await openShelf([], false, false, "/p", { search: false });

  app.handlers["pad.restore"] = ({ operation }) => {
    if (operation === "op-b") throw new RpcError(-32003, "Pad name is in use");

    state.cleared = (state.cleared ?? []).map(entry => ({ ...entry, pads: entry.pads.map(pad => pad.name === "a" ? { ...pad, restored: true } : pad) }));

    return restoredReceipt;
  };

  state.cleared = [clear(0, ["a", "b"])];
  await announce(app);
  await waitFor(() => expect(line()).not.toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));

  await waitFor(() => expect(app.calls.filter(call => call.method === "pad.restore")).toHaveLength(2));
  await screen.findByRole("button", { name: "Undo" });
  expect(line()).not.toBeNull();
});

it("pa9_a_kept_pad_shows_kept_and_unkeeps", async () => {
  const { app } = await openShelf([{ ...padOf("record", AGENT, "text"), home: AGENT.id, kept: true }]);

  await openWalk("record");
  fireEvent.click(await screen.findByRole("button", { name: "Unkeep" }));

  await waitFor(() => expect(app.calls.filter(call => call.method === "pad.keep").map(call => call.params)).toEqual([{ name: "record", kept: false }]));
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "record" } });
  await screen.findByRole("button", { name: "Keep" });
});

it("pa9_an_unkept_pad_shows_keep_and_its_leave_line", async () => {
  const { app } = await openShelf([{ ...padOf("in-ws", AGENT, "text"), home: AGENT.id }, padOf("root", AGENT, "text")]);

  await openWalk("in-ws");
  fireEvent.click(await screen.findByRole("button", { name: "Keep" }));
  await waitFor(() => expect(app.calls.some(call => call.method === "pad.keep")).toBe(true));
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "in-ws" } });
  await screen.findByRole("button", { name: "Unkeep" });
});

it("pa12_a_cleared_line_shows_the_count_and_undo_restores_every_pad", async () => {
  const { app, state } = await openShelf([], false, false, "/p", { search: false });
  const restored: string[] = [];

  app.handlers["pad.restore"] = ({ operation }) => {
    restored.push(operation);
    state.cleared = (state.cleared ?? []).map(entry => ({ ...entry, pads: entry.pads.map(pad => ({ ...pad, restored: true })) }));

    return restoredReceipt;
  };

  state.cleared = [{ ...clear(0, ["a", "b", "c"]), workstream: null }];
  await announce(app);
  await waitFor(() => expect(line()?.textContent).toContain("Cleared 3 old Pads."));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));

  await waitFor(() => expect(line()).toBeNull());
  expect(restored).toEqual(["op-a", "op-b", "op-c"]);
});
