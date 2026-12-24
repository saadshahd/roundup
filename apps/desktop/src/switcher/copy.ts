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
  close: sharedCopy.close,
  switcherActions: "Actions",
  textMatches: "Text matches",
  searching: "Searching",
  moreMatches: "More matches: add words to narrow",
  agentGone: "Its Agent is gone",
  footerMove: "move",
  footerChoose: "choose",
  footerClose: "close",
  footerCancel: "stop",
  kindTodo: sharedCopy.todo,
  kindPad: sharedCopy.pad,
  kindAgent: sharedCopy.agent,
  footerRecord: "Set key",
  pressAKey: sharedCopy.pressAKey,
  switchProject: sharedCopy.switchProject,
  switcherLabel: "Switch to",
  switcherPlaceholder: sharedCopy.switcherPlaceholder,
  noMatch: sharedCopy.noMatch,
  makeWorkstream: sharedCopy.makeWorkstream,
  workstreamName: (name: string) => `“${name}”`,
} as const;
