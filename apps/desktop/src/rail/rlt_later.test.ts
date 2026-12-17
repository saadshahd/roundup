import { describe, expect, it } from "vitest";
import { attentionHolders, attentionList, queueOrder, raisesAttention } from "./attention";
import { canLater } from "./later";
import { layoutRail } from "./layout";
import { rowAttention } from "./rollup";
import { inheritLater, railTopology } from "../state/railTopology";
import { agent, door, workstream } from "../testing/nodes";

const view = { collapsed: new Set<string>(), unfolded: new Set<string | null>(), now: 0 };

const keys = (rows: ReturnType<typeof layoutRail>) => rows.map(row => row.key);

const tree = () => inheritLater([
  workstream("active", { order: 0 }),
  door("deferred", "needs-you", "ask", { order: 1, later: true }),
  agent("child", "error", "boom", { parent: "deferred", order: 0 }),
  agent("loose", "needs-you", "ask", { order: 2, later: true }),
  agent("live", "needs-you", "ask", { order: 3 }),
]);

describe("rail later", () => {
  it("rlt1_the_row_and_multi_select_menus_offer_the_move_on_root_items_only", () => {
    const nodes = tree();

    expect(nodes.filter(canLater).map(node => node.id)).toEqual(["active", "deferred", "loose", "live"]);
  });

  it("rlt2_a_deferred_root_leaves_the_active_sections_and_the_strip", () => {
    const topology = railTopology(tree());

    expect(keys(layoutRail(topology, view, "workstreams"))).toEqual(["node:active"]);
    expect(keys(layoutRail(topology, view, "agents"))).toEqual(["node:live"]);
    expect(keys(layoutRail(topology, view, "later"))).toEqual(["node:deferred", "node:child", "node:loose"]);
  });

  it("rlt2_one_function_leaves_a_deferred_subtree_out_of_every_attention_count", () => {
    const nodes = tree();

    expect(nodes.filter(raisesAttention).map(node => node.id)).toEqual(["live"]);
    expect(attentionList(nodes, []).map(entry => entry.kind === "agent" ? entry.node.id : "")).toEqual(["live"]);
    expect(attentionHolders(nodes, [])).toHaveLength(1);
    expect(queueOrder([{ path: "p", name: "p", nodes }]).map(item => item.node.id)).toEqual(["live"]);
    const hushed = door("deferred", "needs-you", "ask", { later: true });

    expect(rowAttention(railTopology(nodes), hushed, () => false)).toEqual({ needsYou: 0, error: 0 });
  });

  it("rlt3_selecting_a_deferred_node_keeps_it_deferred", () => {
    const topology = railTopology(tree());

    expect(topology.deferred[topology.index.get("child") ?? -1]).toBe(true);
    expect(tree().find(node => node.id === "child")?.later).toBe(true);
  });

  it("rlt5_one_topology_pass_serves_active_and_deferred_roots_at_40_and_400", () => {
    for (const size of [40, 400]) {
      const nodes = Array.from({ length: size }, (_, at) => agent(`a${at}`, "idle", "x", { order: at, later: at % 4 === 0 }));
      const topology = railTopology(nodes);
      const active = layoutRail(topology, view, "agents");
      const deferred = layoutRail(topology, view, "later");

      expect(active.length + deferred.length).toBe(size);
      expect(deferred).toHaveLength(size / 4);
      expect(topology.deferred).toHaveLength(size);
    }
  });
});
