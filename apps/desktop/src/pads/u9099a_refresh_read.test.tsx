import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { padReadStorage } from "./padRead";
import { AGENT, openPad, openShelf, padOf } from "./padsFixture";
import { USER } from "../testing/nodes";
import type { Touch } from "@contracts/Touch";

afterEach(cleanup);

const touch = (actor: Touch["actor"], verb: Touch["verb"], at: number): Touch => ({ actor, verb, item: "pad:auth-notes", at });

const openLogged = async () => {
  const pad = { ...padOf("auth-notes", AGENT, "v1"), revision: 1 };
  const shelf = await openShelf([pad], false, false, "/p", { read: { [pad.incarnation]: "1" } });
  const read = shelf.app.handlers["pad.read"];
  let clock = Date.now();
  const reads: { touch?: boolean }[] = [];

  if (!read) throw new Error("no pad.read handler");

  shelf.app.handlers["pad.read"] = (params) => {
    reads.push(params);

    if (params.touch !== false) shelf.state.history.push(touch(USER, "read", ++clock));

    return read(params);
  };

  shelf.state.history.push(touch(AGENT, "wrote", ++clock));
  await openPad("auth-notes");
  await waitFor(() => expect(reads).not.toHaveLength(0));

  const change = () => {
    shelf.state.pads = [{ ...pad, text: "v2", revision: 2 }];
    shelf.state.history.push(touch(AGENT, "wrote", ++clock));
    shelf.app.emit({ actor: AGENT, name: "pad.changed", data: { name: "auth-notes" } });
  };

  return { ...shelf, pad, change, reads };
};

describe("u9099a a Pad refresh's read Touch", () => {
  it("u9099a_a_refresh_read_never_shows_as_you_read", async () => {
    const { calls, change, reads } = await openLogged();
    const before = calls().length;
    const readsBefore = reads.length;

    change();
    await waitFor(() => expect(calls().slice(before)).toContain("pad.get"));
    await waitFor(() => expect(reads.slice(readsBefore)).not.toHaveLength(0));

    expect(reads.slice(readsBefore).every(params => params.touch === false)).toBe(true);
  });

  it("u9099a_a_refresh_read_leaves_the_unread_mark_alone", async () => {
    const { change, pad, reads } = await openLogged();
    const readsBefore = reads.length;

    change();
    await waitFor(() => expect(reads.length).toBeGreaterThan(readsBefore));
    await new Promise(done => setTimeout(done, 0));

    expect(padReadStorage("/p").read()).toEqual({ [pad.incarnation]: "1" });
  });
});
