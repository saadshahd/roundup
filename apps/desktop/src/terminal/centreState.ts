import type { ConnectedProject } from "../state/connectedProject";
import { isProvisional } from "../state/rail";
import { doorStatus, doorTerminalId } from "../state/doorNode";

export const centreState = (connected: ConnectedProject, node: Parameters<typeof doorStatus>[0]) => {
  const live = !!node && doorTerminalId(node) !== null && connected.rail.exitOf(node) === null && connected.daemonExit() === null;

  return {
    "data-starting": node && isProvisional(node) ? "" : undefined,
    "data-live": live ? "" : undefined,
    "data-waiting": live && doorStatus(node)?.kind === "needs-you" && !(node && connected.rail.dismissed(node)) ? "" : undefined,
  };
};
