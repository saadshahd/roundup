import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { ChangedStatus } from "@contracts/agent/ChangedStatus";
import { copy } from "./copy";

export const statusText: Record<ChangedStatus, string> = {
  added: copy.statusNew,
  modified: copy.statusModified,
  renamed: copy.statusRenamed,
  deleted: copy.statusDeleted,
  untracked: copy.statusNew,
};

export const isNew = (status: ChangedStatus | null): boolean => status === "added" || status === "untracked";

export const changedPath = (root: string, file: ChangedFile): string => `${root.replace(/\/+$/, "")}/${file.path}`;
