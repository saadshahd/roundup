import { copy as sharedCopy } from "../sharedCopy";
import { versionNumber, withHomeAsTilde } from "./projectPath";

export const linkCopy = {
  /** @prose */
  walkFinished: (pad: string, link: string) => `The user finished the walk of the Pad ${pad}: ${link}`,
  /** @prose */
  notOpened: (url: string, cause: string) => `link not opened: ${url}: ${cause}`,
  /** The digest the Daemon hashes a Project path with; not shown. */
  keyDigest: "SHA-256",
  /** @prose */
  noOwner: "no running Project owns it",
  /** @prose */
  noShelfTab: (tab: string) => `There is no Bench tab "${tab}".`,
  /** @prose */
  shelfLinkForm: (tab: string) => `The Bench link for "${tab}" takes only a project.`,
  /** @prose */
  settingsLinkForm: (page: string) => `The Settings link for "${page}" takes only a project and a control.`,
  /** @prose */
  placeProject: (key: string) => `The Project ${key} is not open.`,
  /** @prose */
  placeNoProject: "The link does not name a Project.",
  restoreTitle: "Restore cleared work",
  restoreAction: (count: number) => `${sharedCopy.restore} ${count} ${count === 1 ? "item" : "items"}`,
  restoringBusy: sharedCopy.restoring,
  restoreGone: "restore expired",
  closed: (project: string) => `${project} is not open.`,
  openProject: sharedCopy.openEvidence,
} as const;

export const storageCopy = {
  incompatible: sharedCopy.storageIncompatible,
  restoring: "Restoring saved work…",
  restoreRetry: sharedCopy.retry,
  deleteSaved: "Delete saved data",
} as const;

const openProjectRetry = "Use Open Project to try again.";

export const copy = {
  loadingProject: "Loading Project…",
  projectMenuLabel: (name: string, fallback: string) => name === "agent.new-with-prompt" ? "New Agent with a Prompt…" : name === "attention.jump" ? "Jump to What Needs You" : name === "leader.changes" ? "Review Changes" : name === "project.choose-folder" ? "Open Folder…" : fallback,
  openProjectRetry,
  openProjectFailed: "Opening failed",
  /** @prose */
  openProjectRecovery: (path: string, cause: string) => `${path}: ${cause} ${openProjectRetry}`,
  openUser: sharedCopy.you,
  openProjectTitle: "Open Project?",
  openProjectChoice: sharedCopy.openDraft,
  refuseProject: "Refuse",
  /** @prose */
  openProjectQuestion: (agent: string, source: string) => `${agent} in ${source} asks to open`,
  openRefused: (path: string) => `The user refused to open ${path}. Ask the user before trying again.`,
  openConnectionLost: (path: string) => `The App connection was lost while opening ${path}. Check open Projects before retrying.`,
  claudeBinary: (version: string, path: string) => `claude ${versionNumber(version)}  ${withHomeAsTilde(path)}`,
  opencodeBinary: (version: string, path: string) => `opencode ${versionNumber(version)}  ${withHomeAsTilde(path)}`,
  opencodeNotFound: "OpenCode is unavailable. Install OpenCode and try again.",
  recentFolders: "Recent Projects",
  welcome: "Welcome to roundup",
  checksLabel: "First-run checks",
  claudeName: sharedCopy.slashSource,
  coreName: sharedCopy.herdrCore,
  checking: sharedCopy.checking,
  copyFix: sharedCopy.copy,
  ghName: "gh",
  notFound: "not found",
  ghSignedIn: "signed in",
  ghNotSignedIn: "not signed in (optional)",
  claudeFix: "Install Claude Code, then press Check again.",
  ghNeeds: "PR chips and the Door's GitHub tools need it.",
  coreInstallCommand: sharedCopy.coreInstallCommand,
  checkAgain: "Check again",
  copyFixFailed: (cause: string) => `Not copied: ${cause}`,
  ghAuthCommand: "gh auth login",
  todoUndo: sharedCopy.todoUndo,
  redo: sharedCopy.redo,
  openAFolderToStart: "Choose a Project",
  chooseFolder: sharedCopy.chooseFolder,
  emptyTodosLine: sharedCopy.emptyTodosLine,
  emptyPadsLine: sharedCopy.emptyPadsLine,
  todos: sharedCopy.todos,
  pads: sharedCopy.pads,
  reopen: sharedCopy.reopen,
  /** @prose */
  projectStartRecovery: (name: string, stage: string, cause: string) => `${name}: ${stage} failed: ${cause}. Inspect it before retrying.`,
  openProjectUnknown: "Outcome unknown",
  /** @prose */
  projectStartUnknown: (name: string) => `The outcome is unknown. ${name} was created and may have launched. Check the Rail before starting again.`,
  /** @prose */
  projectStartUnknownReply: (path: string, id: string) => `The outcome is unknown. Row ${id} in ${path} was created and may have launched. Inspect that row before starting again.`,
  projectStartStage: "start",
  /** @prose */
  projectStartFailed: (path: string, id: string, stage: string, cause: string) => `${path}: row ${id} was created; ${stage} failed: ${cause}. Inspect it before retrying.`,
  close: sharedCopy.close,
  closeShelf: sharedCopy.closeShelf,
  maximise: sharedCopy.maximise,
  restore: sharedCopy.restore,
  newAgent: sharedCopy.newAgent,
  newWorkstreamTitle: sharedCopy.newWorkstreamTitle,
  rail: sharedCopy.rail,
  shelfLabel: sharedCopy.shelfLabel,
  centreRegion: "Centre",
} as const;

export const menuBarCopy = {
  waiting: sharedCopy.waiting,
  ready: "Ready",
  empty: "Nothing for you",
  open: "Open roundup",
  more: (count: number) => `${count} more…`,
  earlier: (count: number) => `${count} earlier…`,
  /** @prose */
  subtitle: (live: string, project: string | null) => (project === null ? live : sharedCopy.dotted(live, project)),
};
