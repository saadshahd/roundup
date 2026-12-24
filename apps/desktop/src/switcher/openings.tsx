import { flush, lazy } from "solid-js";
import { revealTerminal } from "../bubbles/places";
import { openThroughRow } from "../shelf/openItem";
import type { useConnectedProject } from "../state/connectedProject";
import type { SearchHit } from "@contracts/search/SearchHit";
import type { Thing } from "./entries";
import { RemovedAgent } from "./RemovedAgent";

const TodoHost = lazy(() => import("../todos/TodoDrawer").then(module => ({ default: module.TodoHost })));

type Connected = Pick<ReturnType<typeof useConnectedProject>, "drawer" | "padCentre" | "project" | "rail">;

export const openThing = ({ drawer, padCentre, project, rail }: Connected, thing: Exclude<Thing, { kind: "action" | "user" }>): void => {
  switch (thing.kind) {
    case "node":
      rail.select(thing.node.id);
      flush();

      return;
    case "terminal": return revealTerminal(rail, project.path, thing.terminal);
    case "pad":
      if (!openThroughRow("pad", thing.name)) padCentre.open(thing.name);

      return;
    case "todo":
      if (!openThroughRow("todo", Number(thing.id))) drawer.open(() => <TodoHost id={Number(thing.id)} />, "key", { kind: "todo", project: project.path });
  }
};

export const openRemoved = ({ drawer, project }: Connected, hit: SearchHit): void => {
  drawer.open(() => <RemovedAgent id={hit.id} said={hit.said ?? null} />, "key", { kind: "removed-agent", project: project.path });
};
