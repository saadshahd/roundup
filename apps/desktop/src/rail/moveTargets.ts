import { moveAcross } from "../app/railMove";
import type { AppSeam } from "../app/seam";
import type { AskRouting } from "../state/asks";
import { descendantsOf } from "../state/railTopology";
import type { RailState } from "../state/rail";
import { copy } from "./copy";
import { focusTarget } from "../keys/focus";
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

type MoveTarget = ReturnType<ReturnType<typeof moveTargets>>[number];

/** RM9814a: a Rail row released on another open Project's tab moves there as the menu's Move to Project does; its own tab, or no tab, takes nothing. */
export const projectTabDrop = (targets: () => readonly MoveTarget[], node: (id: string) => { id: string; name: string } | undefined) => ({
  target: (_id: string, x: number, y: number) => {
    for (const project of targets()) {
      const element = focusTarget(`project.tab.${project.path}`);
      const box = element?.getBoundingClientRect();

      if (element && box && x >= box.left && x < box.right && y >= box.top && y < box.bottom) return { element, attribute: "data-drop-target", project };
    }

    return null;
  },
  onDropOutside: (id: string, { project }: { project: MoveTarget }) => {
    const moved = node(id);

    if (moved) project.move(moved);
  },
});
