import { openPrinted } from "./links";
import type { Printed } from "./links";
import type { ConnectedProject } from "../state/connectedProject";
import type { Failures } from "./failures";
import { isDoor } from "../state/doorNode";

export const createOpener = (connected: ConnectedProject, failures: Failures, openObject?: (url: string, surface: string) => void) => {
  const { app, rail, project } = connected;

  return async (id: string, printed: Printed): Promise<void> => {
    if (printed.kind === "url" && openObject && !/^https?:/i.test(printed.url)) {
      failures.set(id, "link", null);
      openObject(printed.url, project.path);

      return;
    }

    const node = rail.nodes.find((candidate) => isDoor(candidate) && candidate.terminal_id === id);
    const worktree = node?.kind === "agent" ? node.worktree?.path : undefined;
    const failure = await openPrinted((target) => app.openTarget(target), printed, [worktree ?? project.path, project.path, ...worktree ? [worktree] : []]);

    if (failure === null) failures.set(id, "link", null);
    else failures.set(id, "link", failure, { started: true });
  };
};
