import { createMemo } from "solid-js";
import type { Actor } from "@contracts/Actor";
import type { ConnectedProject } from "../state/connectedProject";
import { railOrder, resolvedWorkstream } from "../state/railTopology";
import { copy } from "./copy";

type Scope = { kind: "overview" } | { kind: "workstream" | "agent"; id: string; name: string };

export const shelfScope = (connected: ConnectedProject) => {
  const selected = createMemo<Scope>(() => {
    const node = connected.rail.nodes.find(node => node.id === connected.rail.selected());

    return node && node.kind !== "group" && node.kind !== "extension" ? { kind: node.kind, id: node.id, name: node.name } : { kind: "overview" };
  });

  return {
    label: () => {
      const scope = selected();

      return scope.kind === "overview" ? copy.overview : scope.name;
    },
    home: () => {
      const scope = selected();

      return scope.kind === "overview" ? null : resolvedWorkstream(connected.rail.nodes, scope.id);
    },
    includes: (home: string | null, maker: Actor, owner?: Actor | null) => {
      const scope = selected();
      const is = (actor: Actor | null | undefined) => scope.kind === "agent" && actor?.kind === "agent" && actor.id === scope.id;

      return scope.kind === "overview" || (scope.kind === "workstream" ? home === scope.id : is(maker) || is(owner));
    },
    agent: (): Actor | null => {
      const scope = selected();

      return scope.kind === "agent" ? { kind: "agent", id: scope.id, parent: null } : null;
    },
  };
};

export type Owner = { id: string; name: string; actor: Actor | null };

const USER_OWNER: Actor = { kind: "user", id: "you", parent: null };

export const ownersOnRail = (connected: ConnectedProject): Owner[] => {
  const nodes = connected.rail.nodes;
  const agents = railOrder(nodes).filter(node => node.kind === "agent");

  return [
    { id: "me", name: copy.me, actor: USER_OWNER },
    ...agents.map(node => ({ id: node.id, name: node.name, actor: { kind: "agent", id: node.id, parent: null } satisfies Actor })),
    { id: "unassigned", name: copy.unassigned, actor: null },
  ];
};

export const sameOwner = (a: Actor | null, b: Actor | null) => a === null || b === null ? a === b : a.kind === b.kind && a.id === b.id;

export type OwnerGroup<T> = Owner & { items: T[]; children?: OwnerGroup<T>[] };

export const ownerGroups = <T,>(connected: ConnectedProject, items: readonly T[], ownerOf: (item: T) => Actor | null): OwnerGroup<T>[] => {
  const empty = (): T[] => [];
  const groups = ownersOnRail(connected).map(owner => ({ ...owner, items: empty() }));
  const unassigned = groups[groups.length - 1]!;

  for (const item of items) (groups.find(group => group.actor !== null && sameOwner(group.actor, ownerOf(item))) ?? unassigned).items.push(item);

  return groups;
};
