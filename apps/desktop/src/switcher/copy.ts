import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  copying: sharedCopy.copying,
  switcherRetentionFailure: (operation: "restore" | "retain", project: string) => operation === "restore"
    ? `Your saved search in ${project} could not be restored. Try again to recover it.`
    : `Your search in ${project} won't be kept after reload. Keep this Project open to recover your work.`,
  switcherCopyFailure: "Copy failed. Select the text and copy it yourself.",
  copyQuery: "Copy query",
  retryStorage: sharedCopy.retryStorage,
  queryCopied: sharedCopy.copied,
  discardQuery: "Discard query",
  searching: "Searching",
  kindTodo: sharedCopy.todo,
  kindPad: sharedCopy.pad,
  footerRecord: "Set key",
  pressAKey: sharedCopy.pressAKey,
  switchProject: sharedCopy.switchProject,
  search: "Search",
  firstFound: (count: number) => `First ${count}`,
  searchFailed: "Search failed",
  retry: sharedCopy.retry,
  ended: "Ended",
  removed: "Removed",
  removedAgo: (age: string) => `Removed ${age} ago`,
  doneWhen: (done: string) => `Done when: ${done}`,
  kindAgent: sharedCopy.agent,
  kindWorkstream: sharedCopy.workstream,
  kindTerminal: sharedCopy.terminal,
  kindAction: "Action",
  switcherPlaceholder: sharedCopy.switcherPlaceholder,
  noMatch: sharedCopy.noMatch,
  makeWorkstream: (name: string) => `${sharedCopy.makeWorkstream} “${name}”`,
} as const;
