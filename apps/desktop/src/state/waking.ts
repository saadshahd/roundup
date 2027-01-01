import { createMemo, snapshot } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { isAsleep, isDoor, type DoorNode } from "./doorNode";

type Sleep = Pick<DoorNode, "status" | "ended_by" | "kept_terminal" | "can_resume">;

type Sleeps = ReadonlyMap<string, Sleep>;

const sleepOf = ({ status, ended_by, kept_terminal, can_resume }: DoorNode): Sleep => ({
  status: snapshot(status), can_resume, ...ended_by && { ended_by }, ...kept_terminal !== undefined && { kept_terminal },
});

const isStarting = (node: RailNode): node is DoorNode => isDoor(node) && node.terminal_id === null && node.ended_by === undefined && node.status?.kind === "working";

const sleepsAfter = (known: Sleeps, tree: readonly RailNode[]): Sleeps => new Map(tree.flatMap((node): [string, Sleep][] => {
  const sleep = isAsleep(node) ? sleepOf(node) : isStarting(node) ? known.get(node.id) : undefined;

  return sleep ? [[node.id, sleep]] : [];
}));

export const createWakes = (tree: () => readonly RailNode[]) => {
  const sleeps = createMemo<Sleeps>((known = new Map()) => sleepsAfter(known, tree()));

  return {
    shown: (): readonly RailNode[] => sleeps().size === 0 ? tree() : tree().map(node => isStarting(node) ? { ...node, ...sleeps().get(node.id) } : node),
    has: (id: string): boolean => sleeps().has(id) && tree().some(node => node.id === id && isStarting(node)),
  };
};
