import { openPrinted } from "./links";
import type { Printed } from "./links";
import type { ConnectedProject } from "../state/connectedProject";
import type { Failures } from "./failures";
import type { LinkProbe } from "./linkGestures";
import { pathCheckFor } from "./pathCheck";
import { isDoor, shownTerminalId } from "../state/doorNode";

const basesOf = ({ rail, project }: ConnectedProject, id: string): string[] => {
  const node = rail.nodes.find((candidate) => shownTerminalId(candidate) === id);
  const worktree = node && isDoor(node) ? node.worktree?.path : undefined;

  return [worktree ?? project.path, project.path, ...worktree ? [worktree] : []];
};

export const createLinkProbe = (connected: ConnectedProject, id: string): LinkProbe => {
  const check = pathCheckFor(connected.app);

  return {
    kept: (printed) => printed.kind === "path" ? check.kept(printed, basesOf(connected, id)) : true,
    ask: (printed) => printed.kind === "path" ? check.ask(printed, basesOf(connected, id)) : Promise.resolve(true),
  };
};

export const createOpener = (connected: ConnectedProject, failures: Failures, openObject?: (url: string, surface: string) => void) => {
  const { app, project } = connected;

  return async (id: string, printed: Printed): Promise<void> => {
    if (printed.kind === "url" && openObject && !/^https?:/i.test(printed.url)) {
      failures.set(id, "link", null);
      openObject(printed.url, project.path);

      return;
    }

    const failure = await openPrinted((target) => app.openTarget(target), printed, basesOf(connected, id));

    if (failure === null) failures.set(id, "link", null);
    else failures.set(id, "link", failure, { started: true });
  };
};
