import { plainFailure } from "../../app/refusalCopy";
import { createStore } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { hasConversation } from "../../state/doorNode";
import { railCommand } from "../railCommands";
import type { AppSeam } from "../../app/seam";
import type { ExitState, RailState } from "../../state/rail";

export const createModeRestart = (app: AppSeam, rail: RailState, resume: (node: RailNode, exit: ExitState | null) => void) => {
  const [restarts, setRestarts] = createStore<Record<string, { request: string; pending: boolean } | undefined>>({});

  const restartMode = async (id: string, request = restarts[id]?.request ?? crypto.randomUUID(), engine?: string): Promise<{ kind: "acknowledged" | "pending" } | { kind: "failed" | "unknown"; message: string }> => {
    let claimed = false;
    setRestarts(entries => { if (!entries[id]?.pending) { entries[id] = { request, pending: true }; claimed = true; } });

    if (!claimed) return { kind: "pending" };

    try {
      const outcome = await railCommand(rail, {
        item: id,
        draw: () => rail.launch(id),
        call: () => app.rpc("agent.restartMode", { id, request, ...engine !== undefined && { engine } }),
        terminals: true,
        retry: () => { void restartMode(id, undefined, engine); },
        retryUnknown: () => { void restartMode(id, undefined, engine); },
      });

      if (outcome.kind === "applied") {
        setRestarts(entries => { delete entries[id]; });

        return { kind: "acknowledged" };
      }

      return { kind: outcome.kind === "refused" ? "failed" : "unknown", message: plainFailure(outcome.error) };
    } finally {
      setRestarts(entries => { if (entries[id]) entries[id] = { request, pending: false }; });
    }
  };

  const restartRow = (id: string) => { void restartMode(id); };

  const playRow = (id: string) => {
    const node = rail.nodes.find(candidate => candidate.id === id);

    if (node && hasConversation(node)) resume(node, rail.exitOf(node));
  };

  return { restartMode, restartRow, playRow, restartPending: (id: string) => restarts[id]?.pending ?? false };
};
