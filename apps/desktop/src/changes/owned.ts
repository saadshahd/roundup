import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { OwnedGroup } from "@contracts/agent/OwnedGroup";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import { failureOf } from "../app/failureOf";
import type { RailNode } from "@contracts/agent/RailNode";
import { descendantsOf, isWorkstream } from "../state/railTopology";

export type Reach = { to: "tree" | "branch" } | { group: OwnedGroupKey };

export const reachKey = (reach: Reach | null): string | null => !reach ? null : "group" in reach ? `${reach.group.repo}\0${reach.group.checkout}\0${reach.group.base_commit}` : reach.to;

export type OwnedRead = { failure: null; groups: OwnedGroup[] } | { failure: string; groups: OwnedGroup[] };

export const WRITING = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit"]);

const PATHLESS = new Set(["Bash", "REPL"]);

const GIT_MOVES = /\bgit\b[^;&|\n]*\b(commit|checkout|switch|reset|stash)\b/;

export const movesCheckout = (call: { tool: string; arguments: string }): boolean => call.tool === "Bash" && GIT_MOVES.test(call.arguments);

const TURN_ENDS = ["done", "idle", "error"];

export const watchTurns = (events: Events, id: string, on: { wrote: () => void; ended: () => void }) => events.subscribe(event => {
  if (event.name === "agent.toolCall" && event.data.id === id && WRITING.has(event.data.call.tool) && event.data.call.state !== "running") on.wrote();
  else if (event.name === "agent.status" && event.data.id === id && TURN_ENDS.includes(event.data.status.kind)) on.ended();
});

export const createOwnedChanges = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>, nodes: () => readonly RailNode[] = () => []) => {
  type Cell = [Accessor<OwnedRead | undefined>, Setter<OwnedRead | undefined>];

  const reads = new Map<string, Cell>();
  const generation = new Map<string, number>();

  const cell = (id: string) => {
    const found = reads.get(id);

    if (found) return found;
    const [get, set] = createSignal<OwnedRead | undefined>(undefined);
    const made: Cell = [get, set];

    reads.set(id, made);

    return made;
  };

  const refresh = async (id: string): Promise<OwnedRead | undefined> => {
    if (daemonExit()) return undefined;
    const request = (generation.get(id) ?? 0) + 1;

    generation.set(id, request);
    let groups: OwnedGroup[] = [];
    const failure = await failureOf(async () => { groups = (await app.rpc("agent.ownedChanges", { id })).groups; });

    if (generation.get(id) !== request) return undefined;
    const next: OwnedRead = failure === null ? { failure, groups } : { failure, groups: groupsOf(untrack(() => cell(id)[0]())) };

    cell(id)[1](next);

    return next;
  };

  const wanted = new Map<string, number>();
  const lineages = new Map<string, string>();

  const recordOf = (id: string) => { const node = nodes().find(each => each.id === id);

    return node !== undefined && isWorkstream(node); };

  const lineageOf = (id: string) => descendantsOf(nodes(), id).map(node => `${node.id}>${node.parent}`).sort().join("\0");

  const endsBelow = (id: string, child: string) => descendantsOf(nodes(), id).some(node => node.id === child);

  const stop = events.subscribe(event => {
    if (event.name === "agent.status" && TURN_ENDS.includes(event.data.status.kind)) {
      const child = event.data.id;

      for (const id of wanted.keys()) if (recordOf(id) && endsBelow(id, child)) void refresh(id);
    }

    if (event.name === "agent.toolCall" && event.data.call.state !== "running" && movesCheckout(event.data.call)) { if (wanted.has(event.data.id) || reads.has(event.data.id)) void refresh(event.data.id); }
    else if (event.name === "agent.toolCall" && (WRITING.has(event.data.call.tool) || PATHLESS.has(event.data.call.tool)) && event.data.call.state !== "running") { if (wanted.has(event.data.id)) void refresh(event.data.id); }
    else if (event.name === "agent.status" && TURN_ENDS.includes(event.data.status.kind) && wanted.has(event.data.id) && !recordOf(event.data.id)) void refresh(event.data.id);
  });

  onCleanup(stop);

  return {
    read: (id: string): OwnedRead | undefined => cell(id)[0](),
    refresh,
    watch: (id: string) => {
      wanted.set(id, (wanted.get(id) ?? 0) + 1);

      createEffect(() => recordOf(id) ? lineageOf(id) : undefined, lineage => {
        if (lineage === undefined) return;
        const known = lineages.get(id);

        lineages.set(id, lineage);

        if (known !== undefined && known !== lineage) void refresh(id);
      });

      if (wanted.get(id) === 1) untrack(() => { if (cell(id)[0]() === undefined) void refresh(id); });
      onCleanup(() => { const left = (wanted.get(id) ?? 1) - 1;

 if (left <= 0) wanted.delete(id); else wanted.set(id, left); });
    },
  };
};

export const groupsOf = (read: OwnedRead | undefined): OwnedGroup[] => read?.groups ?? [];

export const ownedCount = (read: OwnedRead | undefined): number => groupsOf(read).reduce((sum, group) => sum + group.files.length, 0);
