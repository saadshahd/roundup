import type { RailNode } from "@contracts/agent/RailNode";
import { isAsleep } from "../../state/doorNode";
import type { AppSeam } from "../../app/seam";
import { isRunning, type RailState } from "../../state/rail";
import { railCommand } from "../railCommands";
import { plainFailure } from "../../app/refusalCopy";
import { coreFailureText } from "../../coreFailure";
import { copy } from "../copy";

export const createAgentRestart = (app: AppSeam, rail: RailState, onFailure: (message: string, item?: string) => void) => {
  const resuming = new Set<string>();

  const restart = async (node: RailNode, mode: "normal" | "yolo", applied?: () => void): Promise<void> => {
    const id = node.id;
    const asleep = isAsleep(node);
    const exited = !isRunning(node, rail.exitOf(node));

    if (resuming.has(id)) return;

    resuming.add(id);

    if (exited) rail.select(id);

    try {
      const outcome = await railCommand(rail, {
        item: id,
        surface: asleep ? "pane" : "rail",
        draw: () => {
          const release = rail.launch(id);
          const lift = exited && !asleep ? rail.drawExit(id, null) : () => {};

          return () => { lift(); release(); };
        },
        call: () => app.rpc("agent.resume", { id, mode }),
        unknown: async error => {
          await rail.refresh({ terminals: true });

          if (rail.failure() !== null) onFailure(copy.resumeOutcomeUnknownTheDaemonMayHaveResumed, id);
          else if (asleep && !rail.launching(id) && isAsleep(rail.nodes.find(each => each.id === id))) onFailure(coreFailureText(plainFailure(error)), id);
        },
      });

      if (outcome.kind === "applied") applied?.();
    } finally { resuming.delete(id); }
  };

  return { restart };
};
