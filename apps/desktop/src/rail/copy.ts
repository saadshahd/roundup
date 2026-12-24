import type { Kind } from "@contracts/Kind";
import type { ClearRefusal } from "@contracts/workstream/ClearRefusal";
import type { WorktreeCiState } from "@contracts/agent/WorktreeCiState";
import type { AgentLoad } from "@contracts/project/AgentLoad";
import type { FseventsdBlame } from "@contracts/project/FseventsdBlame";
import type { LoadLevel } from "@contracts/project/LoadLevel";

import { sizeText } from "../resources/format";
import { clockTime, copy as sharedCopy, staleSuffix, type CopyValue } from "../sharedCopy";

const work = "Work";

const askingYou = "asking you";

const stayReasons: Partial<Record<ClearRefusal, [string, string]>> = {
  asking: [askingYou, askingYou],
  open_todo: ["has an open Todo", "have open Todos"],
  blocker_of_open_todo: ["blocks a Todo", "block a Todo"],
  waiting: ["is waiting", "are waiting"],
};

const unmerged = "Has changes that are not merged";

const clearNotes: Partial<Record<ClearRefusal, string>> = {
  unlanded: unmerged,
  dirty_worktree: unmerged,
  unreported: "Stopped before it reported",
  worktree_unchecked: "Its files could not be checked",
  asking: "Is asking you a question",
  waiting: "Is waiting for another Agent",
  open_todo: "Has an open Todo",
};

const stayOther: [string, string] = ["is kept", "are kept"];

const railDraftLabels = new Map([["rail-task", work], ["rail-name", sharedCopy.name]]);

const dash = "—";

const noCi = "No CI";

const cores = (n: number) => n === 1 ? "1 core" : `${n.toFixed(1)} cores`;

const fseventsdTip = ({ memory_bytes, cores: used, dirs }: FseventsdBlame) =>
  `fseventsd ${[sizeText(memory_bytes), ...(used >= 1 ? [cores(used)] : [])].join(", ")}${dirs.length > 0 ? ` · churn: ${dirs.join(", ")}` : ""}.`;

const megabytes = (bytes: number) => {
  const mb = bytes / 1e6;

  return mb < 10 ? mb.toFixed(1) : Math.round(mb).toString();
};

const removalPlurals = new Intl.PluralRules("en");

const adoptRefusedCounts = new Map([
  ["owned_branch", { one: "has a branch Roundup owns.", many: "have a branch Roundup owns." }],
  ["detached_head", { one: "has no branch checked out.", many: "have no branch checked out." }],
  ["worktree_missing", { one: "is gone.", many: "are gone." }],
  ["operation_in_progress", { one: "has a merge or rebase in progress.", many: "have a merge or rebase in progress." }],
  ["worktree_in_use", { one: "has another Agent working in it.", many: "have another Agent working in them." }],
]);

export const adoptRefusedSaid = (count: number, code: string) => {
  const said = adoptRefusedCounts.get(code);

  return said === undefined ? "cannot be adopted." : removalPlurals.select(count) === "one" ? said.one : said.many;
};

const prKind = (draft: boolean) => draft ? "draft" : "open";

const doorCrashed = "It crashed.";

const doorStopReasons = new Map(Object.entries({
  "exited by signal: stopped by you": "You stopped it.",
  "exited by signal: ended by the memory guard": "The memory guard ended it: this Mac was low on memory.",
  "exited by signal: ended by roundup": "Roundup ended it.",
  "exited by signal: ended by idleness": "It sat idle for ten minutes.",
  "exited by signal: ended by an App quit": "The App quit and ended it.",
  "exited by signal: ended by a Daemon restart": "The Daemon restarted and ended it.",
  "exited by signal: not sent by roundup": doorCrashed,
}));

export const copy = {
  opening: sharedCopy.opening,
  prNeed: { conflicts: "PR conflicts", behind: "PR behind", "check-failed": "PR checks failed" } as const,
  blocked: sharedCopy.blocked,
  retrying: sharedCopy.retrying,
  resuming: sharedCopy.resuming,
  creating: sharedCopy.creating,
  saving: sharedCopy.saving,
  doorStoppedWaiting: (count: number) => `Door stopped · ${count} waiting`,
  orderNotDelivered: (cause?: string) => (cause ? `Undelivered: ${cause}` : ""),
  cantReach: (agent: string, cause: string) => `can't reach ${agent}: ${cause}`,
  resumesAt: (cause: string, at: number) => `${cause} · resumes ${new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}`,
  resumeAgent: (agent: string) => `Resume ${agent}`,
  continueHere: "Continue here",
  continuing: "Continuing",
  continueHereAgent: (agent: string) => `Continue here: ${agent}`,
  collapseRail: "Collapse the Rail",
  expandRail: "Expand the Rail",
  openUnreachable: () => sharedCopy.openDraft,
  retryUnreachable: () => sharedCopy.retryDoor,
  unsent: (count: number | null) => (count === null ? "unsent" : `${count} unsent`),
  unsentName: (count: number | null, agent: string) => `${count === null ? "Unsent" : `${count} unsent`}: ${agent}`,
  unsentYou: "you",
  unsentLoss: (count: number | null, agent: string, senders: string[], updates: number) =>
    count === 0
      ? `Nothing waits for ${agent}.`
      : [count === 1 ? `1 Message may not have reached ${agent}.` : `${count ?? "Some"} Messages may not have reached ${agent}.`, senders.length > 0 ? `From ${senders.join(", ")}.` : "", updates === 1 ? "1 is a roundup update." : updates > 1 ? `${updates} are roundup updates.` : ""].filter(Boolean).join(" "),
  unsentRetryWhy: (count: number | null, agent: string) => {
    const them = count === 1 ? "it" : "them";

    return `Retry writes ${them} to ${agent} again. It costs nothing until ${agent} reads ${them}.`;
  },
  unsentOpenWhy: (agent: string) => `roundup can't read ${agent}'s transcript. Open ${agent} to see why.`,
  unsentTypedOnce: (agent: string) => `${agent} never confirmed these Messages after one typing. Retry can't help: roundup types each Message once.`,
  unsentSendNow: "Send now — I cleared it",
  unsentSending: sharedCopy.sending,
  unsentSendNowWhy: "Send now types a held Message once. It is for when you cleared the box but roundup saw no submit.",
  unsentResent: "Resent",
  unsentDelivered: "delivered",
  unsentRetriedTwice: (agent: string) => `Retry left the same cause twice, so another Retry won't reach ${agent}.`,
  markingDone: "Marking done…",
  create: sharedCopy.create,
  engine: sharedCopy.engine,
  engineDefault: sharedCopy.automatic,
  engineUnavailable: "Unavailable",
  alerts: sharedCopy.alerts,
  alertLevels: { all: sharedCopy.allAlerts, default: sharedCopy.defaultChoice, quiet: "Quiet" },
  held: (count: number) => `${count} held`,
  wouldNotStop: (count: number) => `${count} ${count === 1 ? "program" : "programs"} would not stop`,
  refusedName: (program: { name: string; port: number | null }) => `${program.name}${program.port === null ? "" : ` :${program.port}`}`,
  refusedWhy: (user: string, agent: string) => `runs as ${user} · from ${agent}`,
  removedAgent: "Removed Agent",
  copySudoKill: "Copy sudo kill",
  copySudoKillFor: (name: string, agent: string) => `Copy sudo kill for ${name} from ${agent}`,
  time: (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }),
  addAgentWord: " Agent",
  railDraftTaskTarget: (name: string) => `Work for ${name}`,
  railDraftUnknown: (project: string) => `A submission in ${project} may have completed. Your text stays in its field; reopening does not retry it. Review the target before creating another request.`,
  railDraftConflict: sharedCopy.railDraftConflict,
  railDraftRetention: (project: string, surface: string, operation: "restore" | "retain") => `${railDraftLabels.get(surface) ?? sharedCopy.draftSurface(surface)} in ${project}: ${operation === "restore" ? "stored work could not be restored" : "work could not be saved for reload"}. Keep this window open; copy your work or retry storage.`,
  railDraftUnavailable: "The original target is unavailable. Your text stays in its field.",
  railDraftRetry: "Retry storage",
  restartCore: "Restart core",
  railDraftMissingTarget: "Unavailable target",
  deliverables: sharedCopy.deliverables,
  markDone: sharedCopy.markDone,
  clearDone: sharedCopy.clearDone,
  clearTitle: (count: number) => `Clear ${count} done?`,
  /** @prose */
  clearNone: "Nothing to clear yet",
  /** @prose */
  clearUnread: "Could not read what is done",
  /** @prose */
  clearNotes,
  /** @prose */
  clearNoteOther: "Is still in use",
  clearUndo: "⌘Z brings back what you clear, files included.",
  clearStay: "Stay",
  clearConfirm: (count: number) => `Clear ${count}`,
  clearStayReasons: stayReasons,
  clearStayOther: stayOther,
  clearStayLine: (count: number, reason: string) => `${count} ${reason}`,
  clearFailed: (cause: string) => `Clear done failed: ${cause}`,
  dismissalUnsaved: (agent: string) => `The dismissal for ${agent} did not save; it returns after reload.`,
  dismissedFailure: sharedCopy.dismissedFailure,
  retryStorage: sharedCopy.retryStorage,
  todos: sharedCopy.todos,
  running: sharedCopy.running,
  close: sharedCopy.close,
  drawer: sharedCopy.drawer,
  /** @prose */
  importAgentName: sharedCopy.importAgentName,
  importTitle: sharedCopy.importTitle,
  rename: sharedCopy.rename,
  openAFolder: sharedCopy.openAFolder,
  emptyRailTitle: "No Agents yet",
  emptyRailLine: "Start a Workstream or an Agent.",
  newAgent: sharedCopy.newAgent,
  newAgentWithAPrompt: sharedCopy.newAgentWithAPrompt,
  removeProcessLoss: (name: string) => `Stop the running program for ${name}. Its live Terminal input cannot be restored.`,
  remove: sharedCopy.remove,
  shareMenu: "Share…",
  removeThis: "Remove this",
  removeAll: "Remove all",
  copied: sharedCopy.copied,
  task: work,
  taskHint: "What should the Agent do?",
  keep: sharedCopy.keep,
  pad: sharedCopy.pad,
  padName: sharedCopy.padName,
  retry: sharedCopy.retry,
  dismissFailure: sharedCopy.dismissFailure,
  newWorkstreamOffer: sharedCopy.newWorkstreamOffer,
  newWorkstreamTitle: sharedCopy.newWorkstreamTitle,
  startNow: sharedCopy.startNow,
  inboxFull: "inbox full",
  afterBadge: (id: number) => `after #${id}`,
  takeOutOfQueue: "Remove from queue",
  assign: sharedCopy.assign,
  overview: sharedCopy.overview,
  modesHead: "MODES",
  agentsHead: "AGENTS",
  workstreamsHead: "WORKSTREAMS",
  rail: sharedCopy.rail,
  foldLabel: (row: { count: number; group: "internal" | "idle" }) => `${row.count} ${row.group}`,
  askingTheDoor: "Asking…",
  addWorkstreamWord: sharedCopy.addWorkstreamWord,
  name: sharedCopy.name,
  collapse: sharedCopy.collapse,
  railStrip: sharedCopy.workstreams,
  markName: (name: string, state: string, needs: number, unread: boolean) => [name, state, ...(needs > 0 ? [sharedCopy.needYou(needs)] : []), ...(unread ? [copy.unreadResult] : [])].join(", "),
  expand: "Expand",
  hiddenAgents: (n: number) => `${n} hidden ${sharedCopy.agents}`,
  loadLevel: { high: sharedCopy.high, heavy: "Heavy" } satisfies Record<LoadLevel, string>,
  loadTip: (load: AgentLoad) => [
    `Loading the Mac: ${cores(load.cores)}.`,
    ...(load.top.length > 0 ? [`${load.top.map(p => `${p.name} ${p.cores.toFixed(1)}`).join(", ")}.`] : []),
    ...(load.written_bytes_per_sec > 0 ? [`Writing ${megabytes(load.written_bytes_per_sec)} MB/s.`] : []),
    ...(load.fseventsd ? [fseventsdTip(load.fseventsd)] : []),
  ].join(" "),
  overloaded: "This Mac is overloaded",
  /** @prose */
  overloadWhy: (times: number) => `It has about ${times} times the work its cores can run at once.`,
  overloadAgents: "Agents using it most",
  overloadNoAgent: "No Agent here is using it much",
  overloadCores: (count: number) => cores(count),
  overloadGo: (name: string, project: string | null, count: number) => `Go to ${name}${project === null ? "" : ` in ${project}`}, ${cores(count)}`,
  overloadDismiss: sharedCopy.dismissFailure,
  overloadUntilClear: "Until it clears",
  overloadHour: "For 1 hour",
  overloadMorning: "Until tomorrow",
  overloadEnds: (at: number) => clockTime.format(at),
  liftedChildren: (n: number) => `${n} moving rows`,
  liftedCount: sharedCopy.plus,
  retryDoor: sharedCopy.retryDoor,
  startDoor: sharedCopy.startDoor,
  rowActions: "Row actions",
  openInMenu: "Open in",
  finder: "Finder",
  editorApp: sharedCopy.editor,
  shareWith: sharedCopy.share,
  withSomeone: "With someone…",
  sendTo: (name: string) => `Send to ${name}`,
  moveToMenu: "Move to",
  aWorkstream: "A Workstream…",
  later: "Later",
  settingsMenu: sharedCopy.settings,
  alertsAt: (level: string) => `Alerts: ${level}`,
  phoneAccess: "Phone access",
  skipPermissions: "Skip permissions (YOLO)",
  callItADayFor: sharedCopy.callItADayFor,
  pickUpStopped: sharedCopy.pickUpStopped,
  pickUpFromNote: "Pick up from its note",
  sent: sharedCopy.sent,
  phoneOn: "Phone on",
  phoneOff: "Phone off",
  yoloOn: "YOLO on",
  yoloOff: "YOLO off",
  stop: sharedCopy.stop,
  stopWaiting: (name: string) => `Stop waiting on ${name}`,
  waitsChip: (count: number) => `${count} waits`,
  waitsPopover: (agent: string) => `Waits of ${agent}`,
  alreadyEnded: (name: string) => `Already ended: ${name}`,
  wakeTip: (name: string, more: number) => more === 0 ? `Wakes after ${name}` : `Wakes after ${name} and ${more} more`,
  waitMore: sharedCopy.plus,
  askTip: (name: string | number) => `Asked ${name}`,
  blockedTip: sharedCopy.blockedBy,
  openFolder: sharedCopy.openFolder,
  openInEditor: sharedCopy.openInEditor,
  startingDoor: sharedCopy.startingDoor,
  doorDidNotStart: sharedCopy.doorDidNotStart,
  doorUnconfirmed: "Start is unconfirmed",
  doorNotStarted: sharedCopy.doorNotStarted,
  doorStopped: sharedCopy.doorStopped,
  doorStoppedWithExit: sharedCopy.doorStoppedWithExit,
  doorStoppedBecause: sharedCopy.doorStoppedBecause,
  doorCrashed,
  doorStopReason: (by: string): string | null => doorStopReasons.get(by) ?? null,
  doorStartResumes: sharedCopy.doorStartResumes,
  doorStartFresh: sharedCopy.doorStartFresh,
  worktreeCiText: (state: WorktreeCiState, stale: boolean, label = false) => {
    const values = { passed: "Passed", failed: sharedCopy.draftStatus.failed, running: sharedCopy.running, "no-ci": noCi, conflicts: "Conflicts", error: sharedCopy.error, unknown: "Unknown" };
    const labels = { passed: "CI passed", failed: "CI failed", running: "CI running", "no-ci": noCi, conflicts: "CI conflicts", error: "CI error", unknown: "CI unknown" };

    return `${(label ? labels : values)[state]}${stale ? staleSuffix : ""}`;
  },
  worktreeCiGlyph: (state: WorktreeCiState) => ({ passed: "✓" /* taste-skill-ignore: existing worktree CI check is a state glyph, not decoration. */, failed: "✗", running: "…", "no-ci": dash, conflicts: "!", error: "⚠", unknown: sharedCopy.questionMark }[state]),
  ci: "CI",
  worktreePrText: sharedCopy.worktreePrText,
  worktreePrState: (number: number, stale: boolean) => `PR ${sharedCopy.worktreePrText(number, stale)}`,
  worktreePrOpens: "opens in browser",
  openPrLog: "PR open failed",
  worktreePrChip: (draft: boolean | undefined) => draft === undefined ? "pr" : prKind(draft),
  worktreePrKind: prKind,
  worktreeStale: staleSuffix,
  worktreeAge: (age: string) => ` ${age}`,
  worktreeReadAgo: sharedCopy.readAgo,
  startMachine: "Machine",
  thisMac: sharedCopy.thisMac,
  machineOffline: "offline",
  machineAway: "away",
  reportMark: "🐞",
  reportsDrafted: (count: number) => `${count} ${count === 1 ? "report" : "reports"} drafted`,
  openOnPhone: (phone: string) => `Open on ${phone}`,
  disconnectPhone: "Disconnect phone",
  ciMark: sharedCopy.githubCi,
  ciMarkTip: (repo: string) => `${sharedCopy.githubCi}, ${repo}`,
  stopCancelsRun: "Ends GitHub run",
  stopCiMessage: "This ends its run on GitHub CI. Its Todo comes back to you.",
  noMatch: sharedCopy.noMatch,
  sendToAgentMenu: sharedCopy.sendToAgentMenu,
  renameChord: sharedCopy.renameChord,
  addMenu: "Add",
  addTerminalMenu: sharedCopy.terminal,
  copyLink: sharedCopy.copyLink,
  restart: sharedCopy.restart,
  restarting: sharedCopy.restarting,
  handOff: "Hand off",
  handOffWorking: "Hand off: this Agent is working. Hand off is available once it is idle or needs you.",
  pickUp: sharedCopy.pickUp,
  callItADay: sharedCopy.callItADay,
  failed: sharedCopy.failed,
  newMode: sharedCopy.newMode,
  makeWorkstream: sharedCopy.makeWorkstream,
  saveAsMode: "Save as Mode…",
  saveAsModeTitle: "Save as Mode",
  saveMode: sharedCopy.save,
  modeWord: "Mode",
  stopped: "Stopped",
  refused: "Refused",
  createMode: "Create Mode",
  adoptWord: "Adopt Worktree",
  openShareLink: sharedCopy.openShareLink,
  adoptTitle: "Adopt a Worktree",
  adoptHint: "Start an Agent in a Worktree you already work in. Its branch, commits and files stay as they are.",
  adoptLoading: "Looking for Worktrees",
  adoptNone: "This Project has no other Worktrees.",
  adoptDetached: "Detached HEAD",
  adoptDirty: "Uncommitted changes",
  adoptAhead: (count: number) => `${count} past Base`,
  adoptFilterLabel: "Filter Worktrees",
  adoptFilterPlaceholder: "Branch or path",
  adoptRefusedLabel: "Refused Worktrees",
  adoptRefusedCount: (count: number, said: string) => `${count} ${removalPlurals.select(count) === "one" ? "Worktree" : sharedCopy.worktrees} ${said}`,
  adoptRefusedRow: sharedCopy.dotted,
  adoptFailed: "The Worktree could not be adopted.",
  modePrompt: sharedCopy.modePrompt,
  modePromptMenu: sharedCopy.modePromptMenu,
  modePromptFor: (name: string) => `First prompt · ${name}`,
  modePromptPlaceholder: "Your first prompt",
  modePromptConflict: "The saved first prompt changed. Your text stays in its field; saving replaces the saved prompt.",
  modePromptHint: "Sent as the first message each time you restart this Mode.",
  changeReopened: sharedCopy.changeReopened,
  todo: sharedCopy.todo,
  newTodoTitle: sharedCopy.newTodoTitle,
  resume: sharedCopy.resume,
  resumeOutcomeUnknownTheDaemonMayHaveResumed: "Resume status is unknown. It may have resumed.",
  removeQuestion: sharedCopy.removeQuestion,
  removeWorkstreamQuestion: (name: string) => `Remove “${name}”?`,
  doneTodoCount: (count: number) => `${count} done ${removalPlurals.select(count) === "one" ? sharedCopy.todo : sharedCopy.todos}`,
  openTodoCount: (count: number) => `${count} open ${removalPlurals.select(count) === "one" ? sharedCopy.todo : sharedCopy.todos}`,
  removalPadCount: (count: number) => `${count} ${removalPlurals.select(count) === "one" ? sharedCopy.pad : sharedCopy.pads}`,
  staysRemoveThis: (items: string) => `Stays: ${items}`,
  listUnread: (list: "todo" | "pad") => `${list === "todo" ? sharedCopy.todos : sharedCopy.pads} could not be read.`,
  goes: (value1: CopyValue) => `Goes: ${value1}`,
  needsYou: sharedCopy.needsYou,
  padNeedMark: (count: CopyValue) => `▤ ${count}`,
  todoProgress: (done: CopyValue, total: CopyValue) => `${done}/${total} Todos`,
  comma: sharedCopy.comma,
  andMore: sharedCopy.andMore,
  endedByIdleness: "Ended by idleness",
  unreadResult: "Unread result",
  stopQuestion: (name: string) => `Stop ${name}?`,
  restartQuestion: (name: string) => `Restart ${name}?`,
  group: "Group",
  removeSelectionQuestion: "Remove selected rows?",
  moveTo: sharedCopy.moveTo,
  laterHead: "LATER",
  moveToLater: sharedCopy.moveToLater,
  moveBackFromLater: "Move back from Later",
  moveToProject: "Move to Project",
  moveToMachine: (machine: string) => `Move to ${machine}`,
  moveFailed: (name: string) => `Not moved: ${name}`,
} as const;

export const stateLabel = (state: Kind): string =>
  ({ idle: "Idle", working: sharedCopy.working, blocked: sharedCopy.blocked, "needs-you": sharedCopy.needsYou, error: sharedCopy.error, done: sharedCopy.done })[state];
