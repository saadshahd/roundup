import type { RailNode } from "@contracts/agent/RailNode";
import { isNotFound, railCommand } from "../rail/railCommands";
import type { ConnectedProject } from "../state/connectedProject";
import type { Tally } from "../state/continuation";

export const endedOutside = (nodes: readonly RailNode[]): RailNode[] =>
  nodes.filter(
    (node) =>
      node.kind === "agent" && node.ended_by === "host_died" && node.can_resume,
  );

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
