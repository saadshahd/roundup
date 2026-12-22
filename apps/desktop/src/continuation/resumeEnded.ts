import type { RailNode } from "@contracts/agent/RailNode";
import { isNotFound, railCommand } from "../rail/railCommands";
import type { ConnectedProject } from "../state/connectedProject";
import type { Tally } from "../state/continuation";

/**
 * U8825a: the Agents whose last run a signal ended that neither the user nor any part of roundup sent. An Agent the
 * user stopped, the memory guard ended or that exited on its own is not one (P9).
 */
export const endedOutside = (nodes: readonly RailNode[]): RailNode[] =>
  nodes.filter(
    (node) =>
      node.kind === "agent" && node.ended_by === "host_died" && node.can_resume,
  );

/** U8825a: resumes each such Agent of the Project through ▶'s own `agent.resume`; a failed one keeps its ▶ and its reason on its Row. */
export const resumeEndedOutside = async ({
  app,
  rail,
  daemonExit,
}: ConnectedProject): Promise<Tally> => {
  if (daemonExit() !== null) return { resumed: 0, failed: 0 };

  const outcomes = await Promise.all(
    endedOutside(rail.nodes).map((node) =>
      railCommand(rail, {
        item: node.id,
        call: () => app.rpc("agent.resume", { id: node.id }),
        terminals: true,
      }),
    ),
  );

  const resumed = outcomes.filter(
    (outcome) => outcome.kind === "applied",
  ).length;

  const gone = outcomes.filter(
    (outcome) => outcome.kind !== "applied" && isNotFound(outcome.error),
  ).length;

  return { resumed, failed: outcomes.length - resumed - gone };
};
