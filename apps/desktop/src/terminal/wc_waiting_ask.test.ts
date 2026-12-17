import { describe, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { WaitingRecord } from "@contracts/WaitingRecord";
import type { PadRow } from "@contracts/pad/PadRow";
import { agent, info } from "../testing/nodes";
import { waitingAsk } from "./waitingAsk";

const waiting = (label: string): Extract<RailNode, { kind: "agent" }> => agent("a", "needs-you", label, { terminal_id: "t-a" });

const withRecord = (waiting: WaitingRecord): Extract<RailNode, { kind: "agent" }> => agent("a", "needs-you", "asks: label", { terminal_id: "t-a", status: { kind: "needs-you", label: "asks: label", since: 1, finished: "0", waiting } });

const program = (label: string) => info("t-a", { status: { kind: "needs-you", label, since: 1, finished: "0" } });

const pad = (why: string, at: number, by = "a"): PadRow => {
  const actor = { kind: "agent", id: by, parent: null } as const;

  return { incarnation: `p${at}`, name: `p${at}`, updated_at: 0, revision: 1, home: null, visibility: "shown", creator: actor, need: { kind: "pick", why, by: actor, at } };
};

describe("wc the ask", () => {
  it("wc2_the_ask_reads_record_then_program_status_then_pad_need_then_label", () => {
    expect(waitingAsk(waiting("asks: label"), [program("program")], [pad("need", 1)])).toBe("program");
    expect(waitingAsk(waiting("asks: label"), [info("t-a")], [pad("old", 1), pad("need", 2), pad("other", 3, "b")])).toBe("need");
    expect(waitingAsk(waiting("asks: label"), [info("t-a")], [])).toBe("label");
    expect(waitingAsk(waiting(""), [info("t-a")], [])).toBe("");
    expect(waitingAsk(withRecord({ weight: "quick", ask: "record" }), [program("program")], [pad("need", 1)])).toBe("record");
  });

  it("wc1_a_long_ask_is_whole_text_with_no_character_cut", () => {
    const long = "x".repeat(100);

    expect(waitingAsk(waiting(`asks: <b>${long}</b>‮evil`), [], [])).toBe(`<b>${long}</b>evil`);
    expect(waitingAsk(waiting("asks: <b>hi</b>‮⁦"), [], [])).toBe("<b>hi</b>");
  });

  it("wc2_a_question_in_was_doing_is_the_ask", () => {
    expect(waitingAsk(withRecord({ weight: "quick", ask: "Bypassing the PR skips review.", was_doing: "should I bypass merge?" }), [], [])).toBe("should I bypass merge?");
    expect(waitingAsk(withRecord({ weight: "quick", ask: "Run it?", was_doing: "should I bypass merge?" }), [], [])).toBe("Run it?");
    expect(waitingAsk(withRecord({ weight: "quick", ask: "Run it.", was_doing: "cleaning" }), [], [])).toBe("Run it.");
  });

  it("wc3_a_permission_ask_reads_as_one_verb_first_line_without_paths_or_flags", () => {
    const ask = (text: string) => waitingAsk(withRecord({ weight: "quick", ask: text }), [], []);

    expect(ask("Approve Bash: mkdir -p /tmp/gpu-trial/data && cd /private/var/folders/pl/x")).toBe("Run mkdir, cd");
    expect(ask("Bash: FOO=1 sudo /usr/bin/rm -rf /tmp/x | tee out; rm y")).toBe("Run rm, tee");
    expect(ask("Edit: /Users/a/b.ts")).toBe("Edit files");
    expect(waitingAsk(waiting("asks: label"), [program("Approve McpTool: probemcp_probemcp/probe_ping")], [])).toBe("Use probe_ping");
    expect(ask("Should I bypass: merge?")).toBe("Should I bypass: merge?");
  });

  it("wc8_a_word_colon_ask_that_is_no_permission_request_shows_unchanged", () => {
    const ask = (text: string) => waitingAsk(withRecord({ weight: "quick", ask: text }), [], []);

    expect(ask("Warning: tests failed, continue?")).toBe("Warning: tests failed, continue?");
    expect(ask("Note: pick one")).toBe("Note: pick one");
    expect(ask("Approve Warning: x")).toBe("Use Warning");
    expect(ask("WebFetch: https://a.b")).toBe("Fetch a page");
  });
});
