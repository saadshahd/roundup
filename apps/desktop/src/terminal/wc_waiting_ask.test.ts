import { describe, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { PadRow } from "@contracts/pad/PadRow";
import { agent, info } from "../testing/nodes";
import { waitingAsk } from "./waitingAsk";

const waiting = (label: string): Extract<RailNode, { kind: "agent" }> => agent("a", "needs-you", label, { terminal_id: "t-a" });

const program = (label: string) => info("t-a", { status: { kind: "needs-you", label, since: 1, finished: "0" } });

const pad = (why: string, at: number, by = "a"): PadRow => {
  const actor = { kind: "agent", id: by, parent: null } as const;

  return { incarnation: `p${at}`, name: `p${at}`, updated_at: 0, revision: 1, home: null, visibility: "shown", creator: actor, need: { kind: "pick", why, by: actor, at } };
};

describe("wc the ask", () => {
  it("wc2_the_ask_reads_program_status_then_pad_need_then_label", () => {
    expect(waitingAsk(waiting("asks: label"), [program("program")], [pad("need", 1)])).toBe("program");
    expect(waitingAsk(waiting("asks: label"), [info("t-a")], [pad("old", 1), pad("need", 2), pad("other", 3, "b")])).toBe("need");
    expect(waitingAsk(waiting("asks: label"), [info("t-a")], [])).toBe("label");
    expect(waitingAsk(waiting(""), [info("t-a")], [])).toBe("");
  });

  it("wc1_an_ask_is_text_cut_to_one_line", () => {
    const ask = waitingAsk(waiting(`asks: <b>${"x".repeat(100)}</b>‮evil`), [], []);

    expect([...ask]).toHaveLength(60);
    expect(ask.endsWith("…")).toBe(true);
    expect(waitingAsk(waiting("asks: <b>hi</b>‮⁦"), [], [])).toBe("<b>hi</b>");
  });
});
