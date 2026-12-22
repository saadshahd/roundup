import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { openShelf, padOf, AGENT } from "./padsFixture";
import { padReadStorage, padReadTextStorage } from "./padRead";
import type { Pad } from "@contracts/pad/Pad";

vi.setConfig({ testTimeout: 30_000 });

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

const at = (name: string, revision: number, text = `text of ${name}`): Pad => ({ ...padOf(name, AGENT, text), revision });

type Fake = Parameters<NonNullable<NonNullable<Parameters<typeof openShelf>[4]>["wrap"]>>[0];

const gated = (answer: (name: string) => Pad) => {
  const gate = { inflight: 0, peak: 0, waiting: new Array<() => void>() };

  const wrap = (app: Fake) => {
    app.handlers["pad.read"] = ({ name }) => new Promise(resolve => {
      gate.inflight += 1;
      gate.peak = Math.max(gate.peak, gate.inflight);
      gate.waiting.push(() => { gate.inflight -= 1; resolve(answer(name)); });
    });
  };

  const release = async (count: number) => {
    for (let done = 0; done < count; done += 1) {
      await waitFor(() => expect(gate.waiting.length).toBeGreaterThan(0));
      gate.waiting.shift()?.();
    }
  };

  return { gate, wrap, release };
};

describe("u7706b the first Pads list reads each Pad's text in a bounded burst", () => {
  it("u7706b_the_first_list_reads_at_most_four_pads_at_a_time", async () => {
    const pads = Array.from({ length: 40 }, (_, at_) => at(`pad-${at_}`, 2));
    const hold = gated(name => pads.find(pad => pad.name === name) ?? at(name, 2));

    padReadTextStorage("/p").write({});
    await openShelf(pads, false, false, "/p", { read: null, wrap: hold.wrap });
    await waitFor(() => expect(Object.keys(padReadStorage("/p").read() ?? {})).toHaveLength(40));
    await waitFor(() => expect(hold.gate.inflight).toBe(4));
    await hold.release(40);
    await waitFor(() => expect(Object.keys(padReadTextStorage("/p").read() ?? {})).toHaveLength(40));
    expect(hold.gate.peak).toBe(4);
  });

  it("u7706b_a_read_newer_than_the_list_keeps_its_own_revision", async () => {
    const hold = gated(name => at(name, 5, "newer"));

    padReadTextStorage("/p").write({});
    await openShelf([at("plan", 4, "")], false, false, "/p", { read: null, wrap: hold.wrap });
    await waitFor(() => expect(padReadStorage("/p").read()).toEqual({ "fixture-plan": "4" }));
    await hold.release(1);
    await waitFor(() => expect(padReadStorage("/p").read()).toEqual({ "fixture-plan": "5" }));
    expect(padReadTextStorage("/p").read()).toEqual({ "fixture-plan": "newer" });
  });

  it("u7706b_a_stale_read_changes_nothing", async () => {
    const hold = gated(name => at(name, 3, "older"));

    padReadTextStorage("/p").write({ "fixture-plan": "mine" });
    await openShelf([at("plan", 4, "")], false, false, "/p", { read: null, wrap: hold.wrap });
    await hold.release(1);
    await new Promise(resolve => setTimeout(resolve, 50));
    expect(padReadStorage("/p").read()).toEqual({ "fixture-plan": "4" });
    expect(padReadTextStorage("/p").read()).toEqual({ "fixture-plan": "mine" });
  });
});
