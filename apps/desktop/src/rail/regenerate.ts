import type { AppSeam } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailState } from "../state/rail";
import { hasConversation } from "../state/doorNode";
import { isMode } from "../state/railTopology";
import type { MenuEntry } from "../ui/contextMenu";
import { copy } from "./copy";
import type { createNotes } from "./notes";
import { railCommand } from "./railCommands";
import type { RowHistory } from "./rowHistory";

export const createRegenerate = (app: Pick<AppSeam, "rpc">, rail: RailState, notes: Pick<ReturnType<typeof createNotes>, "tell" | "hold">, history: RowHistory) => {
  const running = new Set<string>();

  const run = async (node: RailNode) => {
    const { id, name } = node;
    const lift = notes.hold(id, copy.naming);

    running.add(id);

    try {
      const outcome = await railCommand(rail, { item: id, label: copy.regenerateName, call: () => app.rpc("rail.regenerateName", { id }) });

      if (outcome.kind !== "applied") return;
      const next = outcome.value.name;

      lift();

      if (next === name) notes.tell(id, copy.sameName);
      else history.record(copy.undoRegenerate(next), () => rail.rename(id, name).then(() => true), () => rail.rename(id, next).then(() => true));
    } finally {
      running.delete(id);
      lift();
    }
  };

  return (node: RailNode): MenuEntry[] => !hasConversation(node) || isMode(node) || running.has(node.id) ? [] : [{ id: "regenerate-name", label: copy.regenerateName, run: () => run(node) }];
};
