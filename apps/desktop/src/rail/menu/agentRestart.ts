import type { RailNode } from "@contracts/agent/RailNode";
import { isDoor } from "../../state/doorNode";
import type { AppSeam } from "../../app/seam";
import { isRunning, type RailState } from "../../state/rail";
import { railCommand } from "../railCommands";
import { copy } from "../copy";

export const createAgentRestart = (app: AppSeam, rail: RailState, onFailure: (message: string, item?: string) => void) => {
  const resuming = new Set<string>();

  const restart = async (node: RailNode, mode: "normal" | "yolo", applied?: () => void): Promise<void> => {
    const id = node.id;
    const exited = !isRunning(node, rail.exitOf(node));

    if (resuming.has(id)) return;

    resuming.add(id);

    if (exited) rail.select(id);

    try {
      const outcome = await railCommand(rail, {
        item: id,
        draw: () => {
          const release = rail.launch(id);
          const lift = exited ? rail.drawExit(id, null) : () => {};

          return () => { lift(); release(); };
        },
        call: () => app.rpc("agent.resume", { id, mode }),
        unknown: async () => {
          await rail.refresh({ terminals: true });

          if (rail.failure() !== null) onFailure(copy.resumeOutcomeUnknownTheDaemonMayHaveResumed, id);
        },
      });

      if (outcome.kind === "applied") applied?.();
    } finally { resuming.delete(id); }
  };

  return { restart };
};
