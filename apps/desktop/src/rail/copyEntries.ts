import { writeText } from "../app/clipboard";
import { failureOf } from "../app/failureOf";
import { isDoor } from "../state/doorNode";
import type { ConnectedProject } from "../state/connectedProject";
import type { RailNode } from "@contracts/agent/RailNode";
import type { MenuEntry } from "../ui/contextMenu";
import { copy } from "./copy";

export const copyEntries = ({ app, worktrees }: Pick<ConnectedProject, "app" | "worktrees">, node: RailNode, { copied, fail }: { copied: () => void; fail: (message: string) => void }): MenuEntry[] => {
  if (!isDoor(node)) return [];

  const read = worktrees.read(node.id);

  const values = [
    ["pr", copy.copyPr, read?.failure === null ? read.state.pr?.url : undefined],
    ["branch", copy.copyBranch, node.worktree?.branch],
    ["path", copy.copyPath, node.worktree?.path],
    ["session", copy.copySession, node.conversation ?? undefined],
  ] as const;

  return values.flatMap(([id, label, value]) => value === undefined ? [] : [{ id: `copy:${id}`, label, run: async () => {
    const failed = await failureOf(() => writeText(app, value));

    if (failed === null) copied();
    else fail(failed);
  } }]);
};
