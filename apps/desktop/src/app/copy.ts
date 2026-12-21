import { labels, copy as sharedCopy, type CopyValue } from "../sharedCopy";

export const storageCopy = {
  saveRetry: "Retry saving",
  // U8909b: names what is unsaved and what to do; the cause goes to the App log, never here.
  /** @prose */
  failure: (problems: readonly { key: string }[]) => {
    const work = [...new Set(problems.map(problem => labels.get(problem.key.split(":")[1] ?? "") ?? "your changes"))];

    return `Could not save ${work.join(", ")}. Retry before you quit, or these changes are lost.`;
  },
} as const;

export const copy = {
  stopFirst: (agent: string) => `stop ${agent} first`,
  movedTwice: (item: string, from: string, to: string) => `${item} shows in both Projects, ${from} and ${to}.`,
  osIntegrationLog: "OS integration failed",
  materialFollowLog: "Material follow failed",
  scrollbarsLoadLog: "Scrollbars failed to load",
  openLinkLog: "Link open failed",
  retrying: sharedCopy.retrying,
  rpcFailure: sharedCopy.rpcFailure,
  captureOff: (cause: string) => `Quick capture could not start. ${cause}`,
  resources: sharedCopy.resources,
  switchProject: sharedCopy.switchProject,
  closeView: sharedCopy.closeView,
  deliverables: sharedCopy.deliverables,
  dismissFailure: sharedCopy.dismissFailure,
  openDraft: sharedCopy.openDraft,
  alertAgentGone: sharedCopy.alertAgentGone,
  openEvidence: sharedCopy.openEvidence,
  recoverNotes: sharedCopy.recoverNotes,
  todoDeleteRetry: sharedCopy.todoDeleteRetry,
  quitAndRunJustAppAgainToRebuild: "Quit and run `just app` again to rebuild it.",
  theDaemonIsOlderThanTheApp: (value1: CopyValue) => `This App is newer than the connected version. ${value1}`,
  theDaemonIsNewerThanTheApp: (value1: CopyValue) => `This App is older than the connected version. ${value1}`,
  theAppAndTheDaemonDiffer: (value1: CopyValue) => `The versions differ. ${value1}`,
  theAppAndTheDaemonDiffer2: (value1: CopyValue, value2: CopyValue) => `${value1}: The versions differ. ${value2}`,
  captureATodo: sharedCopy.captureATodo,
  retry: sharedCopy.retry,
  start: sharedCopy.start,
  switcherPlaceholder: sharedCopy.switcherPlaceholder,
  noMatch: sharedCopy.noMatch,
  pasteFailedTheClipboardHoldsAnImageWhich: "Paste failed: The clipboard contains an image instead of text. Save the image, then drop its file on the pane.",
  failed: sharedCopy.failed,
  paste: "Paste",
  drop: sharedCopy.drop,
  clipboardDataUnavailable: "Clipboard data is unavailable.",
  clipboardRetry: "Try again, or copy the content in its source app again.",
  dropRetry: "Drop a PNG, JPEG, GIF or WebP image under 20 MiB.",
  clipboardCopyRetry: "Try again, or select text and use the context menu.",
  copy: sharedCopy.copy,
  daemonExit: (exit: string) => `Disconnected: ${exit}`,
  coreFailure_core_missing: "Terminals are not available on this Mac.",
  coreFailure_unsupported_generation: "Terminals need an update before they can start.",
  coreFailure_core_closed: "The Terminal connection was lost.",
  coreFailure_core_silent: "Terminals did not answer.",
  coreFailure_core_error: "The Terminal could not start.",
  coreFailure_core_protocol: "Terminals answered in a way the App cannot read.",
  coreFailure_core_io: "Terminals could not be reached.",
  coreFailure_registry_unsaved: "Agents cannot start until the core restarts.",
  coreFailure_named: (label: string, agent: string, address: string) =>
    address === "none" ? `${label} Agent ${agent} was affected.` : `${label} Agent ${agent} was on Terminal ${address}.`,
  coreFailure_cause: (cause: string, agent: string, address: string) => {
    const sentence = cause.replace(/[.\s]+$/, "");

    return address === "none" ? `${sentence}. Agent ${agent} was affected.` : `${sentence}. Agent ${agent} was on Terminal ${address}.`;
  },
  clipboardLog: (verb: string) => `${verb} failed`,
} as const;

/** G16: what a coded Daemon refusal says. */
export const refusalWords = {
  generic: "That did not work. Retry it.",
  /** AF8717g: every code about an Agent's folder, as what happened to the Agent. */
  folder: "This Agent could not be set up. Retry it.",
  /** AF8717k: an adopted Agent's work is gone; only Remove helps. */
  gone: "This Agent's work is no longer here. Remove it.",
  unreachable: "The remote did not answer. Retry when it does.",
  fileMissing: "This file is no longer here.",
  fileUnsafe: "This file cannot be shown.",
} as const;
