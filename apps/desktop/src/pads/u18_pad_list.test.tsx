import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import type { Pad } from "@contracts/pad/Pad";
import { afterEach, describe, expect, it } from "vitest";
import {
  AGENT,
  deferred,
  openShelf,
  padOf,
} from "./padsFixture";
import { agent, USER, workstream } from "../testing/nodes";

afterEach(cleanup);

describe("u18 list and ownership", () => {
  it("u18_pad_changed_for_a_new_pad_refetches_pad_list_after_pad_get_and_logs_no_touch", async () => {
    const { app, state, calls } = await openShelf([padOf("auth-notes", AGENT)]);
    await screen.findByText("auth-notes");
    state.pads = [...state.pads, padOf("migrate-plan", AGENT)];

    app.emit({
      actor: AGENT,
      name: "pad.changed",
      data: { name: "migrate-plan" },
    });
    await screen.findByText("migrate-plan");

    expect(
      calls().filter(
        (method) => method !== "daemon.ping" && method !== "terminal.scheme" && method !== "rail.tree" && method !== "terminal.list" && method !== "workstream.queue" && method !== "deliverable.list" && method !== "agent.linksHeader" && method !== "pad.cleared",
      ),
    ).toEqual(["pad.list", "pad.get", "pad.list"]);
    await waitFor(() => expect(calls()).not.toContain("pad.read"));
  });

  it("u5172b_an_event_patch_and_a_refetch_do_not_race", async () => {
    const { app } = await openShelf([padOf("auth-notes", AGENT), padOf("keep", AGENT)]);
    await screen.findByText("auth-notes");
    const reply = deferred<Pad[]>();

    app.handlers["pad.list"] = () => reply.promise;
    app.emit({ actor: AGENT, name: "pad.deleted", data: { name: "auth-notes" } });
    await waitFor(() => expect(document.querySelector('[data-pad="auth-notes"]')).toBeNull());
    expect(document.querySelector('[data-pad="keep"]')).not.toBeNull();
    reply.resolve([padOf("keep", AGENT)]);
    await new Promise((done) => setTimeout(done, 0));
    expect(document.querySelector('[data-pad="auth-notes"]')).toBeNull();
    expect(document.querySelector('[data-pad="keep"]')).not.toBeNull();
  });

  it("u5172c_a_burst_of_refreshes_shares_one_request", async () => {
    const { app, state, calls } = await openShelf([padOf("auth-notes", AGENT)]);
    await screen.findByText("auth-notes");
    const before = calls().filter(method => method === "pad.list").length;
    state.pads = [...state.pads, padOf("newest", AGENT)];

    for (const name of ["a", "b", "c"]) app.emit({ actor: AGENT, name: "pad.changed", data: { name } });
    await screen.findByText("newest");

    expect(calls().filter(method => method === "pad.list").length).toBe(before + 1);
  });

  it("u5172c_a_pad_changed_event_refreshes_without_a_revision", async () => {
    const { app, state } = await openShelf([padOf("auth-notes", AGENT)]);
    await screen.findByText("auth-notes");
    state.pads = [{ ...padOf("auth-notes", AGENT), text: "edited" }, padOf("added", AGENT)];

    app.emit({ actor: AGENT, name: "pad.changed", data: { name: "added" } });

    await screen.findByText("added");
  });
  // Rule 10: u20_an_older_pad_get_reply_that_arrives_late_never_wins proves a late older reply never wins.
});

// PA5 retired U3736's Home groups; the Home name a row shows (PA6) still follows the Rail and a move.
it("pa6_a_pad_row_names_its_current_workstream", async () => {
  const { app, connected, state } = await openShelf([{ ...padOf("notes", AGENT), home: "w1" }]);
  const [original, renamed, destination] = ["Original", "Renamed", "Destination"];
  let tree = [workstream("w1", { name: original }), workstream("w2", { name: destination, order: 1 }), agent("maker", "working", "editing", { parent: "w1" })];
  app.handlers["rail.tree"] = () => tree;
  await connected.rail.refresh();
  const home = () => document.querySelector('[data-pad="notes"] .pads-row-meta')?.textContent;
  await waitFor(() => expect(home()).toBe(original));

  tree = [workstream("w1", { name: renamed }), tree[1]!];
  app.emit({ actor: USER, name: "rail.changed" });
  await waitFor(() => expect(home()).toBe(renamed));
  state.pads = [{ ...state.pads[0]!, home: "w2" }];
  app.emit({ actor: USER, name: "pad.changed", data: { name: "notes" } });
  await waitFor(() => expect(home()).toBe(destination));
});
