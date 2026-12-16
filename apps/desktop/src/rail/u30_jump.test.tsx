import { describe, expect, it } from "vitest";
import type { Kind } from "@contracts/Kind";
import type { RailNode } from "@contracts/agent/RailNode";
import { nextInQueue, queueOrder, type QueueSource } from "./attention";
import { sectionsOf } from "../inbox/rows";
import { agent, door, MINUTE, NOW, terminal } from "../testing/nodes";

const since = (id: string, kind: Kind, minutesAgo: number, over = {}) =>
  agent(id, kind, "x", { status: { kind, label: "x", since: NOW - minutesAgo * MINUTE, finished: "0" }, ...over });

const project = (path: string, nodes: RailNode[]): QueueSource => ({ path, name: path, nodes, dismissed: () => false });

const ids = (...sources: QueueSource[]) => queueOrder(sources).map((item) => item.node.id);

describe("u30 queue order", () => {
  it("u30_error_comes_before_needs_you", () => {
    expect(ids(project("/p", [since("ask", "needs-you", 30), since("boom", "error", 1)]))).toEqual(["boom", "ask"]);
  });

  it("u30_within_a_kind_the_oldest_status_comes_first", () => {
    expect(ids(project("/p", [since("new", "needs-you", 1), since("old", "needs-you", 9)]))).toEqual(["old", "new"]);
  });

  it("u30_a_second_jump_selects_the_next_and_wraps_after_the_last", () => {
    const queue = queueOrder([project("/p", [since("a", "error", 5), since("b", "needs-you", 5)])]);
    const after = (id: string | null) => nextInQueue(queue, { path: "/p", id })?.node.id;

    expect([after(null), after("a"), after("b")]).toEqual(["a", "b", "a"]);
  });

  it("u30_a_door_that_needs_you_is_visited", () => {
    expect(ids(project("/p", [door("lead", "needs-you", "x")]))).toEqual(["lead"]);
  });

  it("u30_with_none_the_queue_is_empty", () => {
    const queue = queueOrder([project("/p", [since("a", "working", 1)])]);

    expect(nextInQueue(queue, { path: "/p", id: "a" })).toBeNull();
  });

  it("u30_equal_kind_and_status_age_are_taken_in_tab_then_the_daemons_order", () => {
    expect(ids(project("/p", [since("first", "needs-you", 5), since("second", "needs-you", 5)]), project("/q", [since("third", "needs-you", 5)]))).toEqual(["first", "second", "third"]);
  });

  it("u30_a_terminal_is_never_visited", () => {
    expect(ids(project("/p", [terminal("t"), since("a", "needs-you", 1)]))).toEqual(["a"]);
  });

  it("qd4_jump_and_the_needs_you_list_follow_the_weight_order", () => {
    const quick = since("quick", "needs-you", 1, { status: { kind: "needs-you", label: "x", since: NOW - MINUTE, finished: "0", waiting: { ask: "a", was_doing: "", keys: [], weight: "quick" } } });
    const deepOld = since("deep-old", "needs-you", 9);
    const deepNew = since("deep-new", "needs-you", 2);

    expect(ids(project("/p", [deepOld]), project("/q", [deepNew, quick]))).toEqual(["quick", "deep-old", "deep-new"]);
    expect(sectionsOf([deepOld, deepNew, quick], []).map((section) => section.id)).toEqual(["quick", "deep-old", "deep-new"]);
  });
});
