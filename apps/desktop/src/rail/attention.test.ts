import { describe, expect, it } from "vitest";
import type { Kind } from "@contracts/Kind";
import type { Status } from "@contracts/Status";
import type { Weight } from "@contracts/Weight";
import { attentionCounts, attentionHolders, attentionOrder } from "./attention";
import { agent, info, MINUTE, NOW } from "../testing/nodes";

const statusOf = (kind: Kind, minutesAgo: number, weight?: Weight): Status => {
  const status: Status = { kind, label: "x", since: NOW - minutesAgo * MINUTE, finished: "0" };

  if (weight) status.waiting = { weight };

  return status;
};

const ask = (id: string, kind: Kind, minutesAgo: number, weight?: Weight) => agent(id, kind, "x", { status: statusOf(kind, minutesAgo, weight) });

const ids = (entries: ReturnType<typeof attentionOrder>) => entries.map(entry => entry.kind === "agent" ? entry.node.id : entry.terminal.id);

describe("quick before deep", () => {
  it("qd1_quick_asks_come_before_deep_oldest_first_within_each", () => {
    const order = attentionOrder([ask("deep-old", "needs-you", 30, "deep"), ask("none", "needs-you", 20), ask("quick-new", "needs-you", 1, "quick"), ask("quick-old", "needs-you", 5, "quick")], []);

    expect(ids(order)).toEqual(["quick-old", "quick-new", "deep-old", "none"]);
  });

  it("qd2_error_outranks_a_quick_ask", () => {
    const order = attentionOrder([ask("quick", "needs-you", 30, "quick"), ask("boom", "error", 1)], []);

    expect(ids(order)).toEqual(["boom", "quick"]);
  });

  it("qd3_a_permission_request_and_a_blocked_permission_report_are_quick", () => {
    const order = attentionOrder([ask("deep", "needs-you", 9, "deep"), ask("native", "needs-you", 1, "quick")], [info("pty", { status: statusOf("needs-you", 0, "quick") })]);

    expect(ids(order)).toEqual(["native", "pty", "deep"]);
  });

  it("qd3_an_undeclared_question_is_deep", () => {
    const order = attentionOrder([ask("question", "needs-you", 30), ask("quick", "needs-you", 1, "quick")], []);

    expect(ids(order)).toEqual(["quick", "question"]);
  });
});

const snoozedAgent = (id: string, until: number) => agent(id, "needs-you", "x", { status: statusOf("needs-you", 1), snoozed_until: until });

describe("snoozed asks", () => {
  const snoozed = (id: string, kind: Kind, until: number) => agent(id, kind, "x", { status: statusOf(kind, 1), snoozed_until: until });

  it("nsz3_a_snoozed_ask_is_left_out_of_the_badge_the_header_the_tab_mark_and_the_jump_order", () => {
    const nodes = [snoozed("later", "needs-you", Date.now() + 3_600_000), snoozed("lapsed", "needs-you", Date.now() - 1), snoozed("boom", "error", Date.now() + 3_600_000)];

    expect(ids(attentionOrder(nodes, []))).toEqual(["boom", "lapsed"]);
    expect(attentionCounts(attentionHolders(nodes, []))).toEqual({ needsYou: 1, error: 1 });
  });
});

it("nsz3_one_function_decides_every_count", async () => {
  const { rowAttention } = await import("./rollup");
  const { queueOf } = await import("../inbox/waitingAsks");
  const later = snoozedAgent("later", Date.now() + 3_600_000);
  const lapsed = snoozedAgent("lapsed", Date.now() - 1);
  const nodes = [later, lapsed];

  expect(attentionCounts(attentionHolders(nodes, [])).needsYou).toBe(1);
  expect(rowAttention(nodes, later, () => false).needsYou).toBe(0);
  expect(rowAttention(nodes, lapsed, () => false).needsYou).toBe(1);
  expect(queueOf([{ path: "p", name: "p", nodes }]).map(entry => entry.id)).toEqual(["lapsed"]);
});
