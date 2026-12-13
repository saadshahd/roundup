import { moveAcross } from "../app/railMove";
import type { AppSeam } from "../app/seam";
import type { AskRouting } from "../state/asks";
import { descendantsOf } from "../state/railTopology";
import type { RailState } from "../state/rail";
import { copy } from "./copy";
import { railCommand } from "./railCommands";

export const moveTargets = (routing: AskRouting | undefined, from: { app: AppSeam; path: string; name: string; rail: RailState }) => () =>
  (routing?.open() ?? []).filter(other => other.path !== from.path).flatMap(other => routing ? [{
    path: other.path,
    name: other.name,
    move: (node: { id: string; name: string }) => {
      void railCommand(from.rail, {
        item: node.id,
        label: copy.moveFailed(node.name),
        draw: () => from.rail.hide([node.id, ...descendantsOf(from.rail.nodes, node.id).map(child => child.id)]),
        call: () => moveAcross(from.app, routing.app.forProject(other.path), node.id, { item: node.name, from: from.name, to: other.name }),
      });
    },
  }] : []);
