import { copy as sharedCopy } from "../sharedCopy";

const editFiles = "Edit files";

const searchFiles = "Search files";

const run = (command: string) => `Run ${command}`;

export const copy = {
  shellTools: ["Bash", "Shell", "shell", "bash", "exec_command", "local_shell"],
  mcpTool: "McpTool",
  askVerbs: { Edit: editFiles, MultiEdit: editFiles, Write: "Write files", NotebookEdit: editFiles, Read: "Read files", Glob: searchFiles, Grep: searchFiles, WebFetch: "Fetch a page", WebSearch: "Search the web" },
  askRun: run,
  askRunCommand: "Run a command",
  askUse: (tool: string) => `Use ${tool}`,
  emulatorReadyLog: "Emulator start failed",
  starting: sharedCopy.starting,
  readAgo: sharedCopy.readAgo,
  runPrinted: run,
  terminalFocusChanged: "Terminal focus changed",
  terminalDestinationUnavailable: "Terminal could not open: its font or layout was not ready.",
  terminalPreparationUnavailable: "Terminal could not open: its renderer was not available.",
  terminalPreparationCancelled: sharedCopy.terminalPreparationCancelled,
  dismissFailure: sharedCopy.dismissFailure,
  error: sharedCopy.error,
  needsYou: sharedCopy.needsYou,
  blocked: sharedCopy.blocked,
  working: sharedCopy.working,
  idle: sharedCopy.idle,
  done: sharedCopy.done,
  tabWithStatus: sharedCopy.named,
  newAgent: sharedCopy.newAgent,
  readOnlyTip: "Read-only: runs on GitHub CI",
  waitingCard: (name: string) => `${name} is waiting`,
  collapseCard: sharedCopy.collapse,
  deep: sharedCopy.deep,
  quick: sharedCopy.quick,
  pillFallback: (name: string) => `${copy.deep} · ${name}`,
  noSelectionTitle: "Nothing selected",
  noSelectionLine: "Pick an Agent in the Rail, or start one.",
  ask: sharedCopy.askBarLabel,
  map: sharedCopy.map,
  emptyOutputLine: "Output from this Agent appears here while it runs.",
  newTerminal: sharedCopy.newTerminal,
  retry: sharedCopy.retry,
  start: sharedCopy.start,
  addWorkstreamWord: sharedCopy.addWorkstreamWord,
  startingDoor: sharedCopy.startingDoor,
  doorDidNotStart: sharedCopy.doorDidNotStart,
  doorNotStarted: sharedCopy.doorNotStarted,
  doorStopped: sharedCopy.doorStopped,
  doorStoppedWithExit: sharedCopy.doorStoppedWithExit,
  doorStoppedBecause: sharedCopy.doorStoppedBecause,
  doorStartResumes: sharedCopy.doorStartResumes,
  doorStartFresh: sharedCopy.doorStartFresh,
  askBarLabel: sharedCopy.askBarLabel,
  askBarShortcut: sharedCopy.askBarShortcut,
  selectCommand: "Select command",
  /** U7191i: the stopped Agent's saved conversation id, shortened; the full id is the tooltip and what Copy writes. */
  conversationBar: "Saved conversation",
  conversationId: (id: string) => `Conversation ${id.slice(0, 8)}…`,
  copy: sharedCopy.copy,
  copying: sharedCopy.copying,
  copied: sharedCopy.copied,
  turnHeader: "Turn command header",
  turnCommandFallback: "command",
  turnRunning: "running",
  turnExit: (code: number) => `exit ${code}`,
  turnCopyOutput: "Copy output",
  turnFold: "Fold",
  turnUnfold: "Unfold",
  turnMinimap: "Turn minimap",
  turnSegment: (command: string, lines: number) => `${command} · ${lines} lines`,
  fork: "Fork",
  forking: "Forking…",
  restart: sharedCopy.restart,
  restarting: sharedCopy.restarting,
  noOutputKeptFromAnEarlierRun: "No output kept from an earlier run.",
  /** The first line is the failure; the cause follows it for the tooltip. */
  terminalRestoreFailed: (cause: string) => `Could not restore Terminal output.\n${cause}`,
  openFailed: (target: string) => `Opening ${target} failed.\nClick the link again to retry.`,
  terminalOutputStopped: (cause: string) => `Terminal output stopped.\n${cause}`,
  outputAttachLog: "terminal output",
  /** @prose */
  /** @prose */
  terminalZoomNotKept: (cause: string) => `Terminal text size not kept: ${cause}`,
  /** @prose */
  terminalSchemeNotSent: (cause: string) => `Terminal colour scheme not sent: ${cause}`,
  /** @prose */
  terminalOutputNotWatched: (cause: string) => `Terminal output not watched: ${cause}`,
  latest: "↓ Latest",
  findLabel: "Find in Terminal",
  findNoMatch: "No matches",
  /** @prose */
  linkNotOpened: (cause: string) => `link not opened: ${cause}`,
  /** @prose */
  pathNotFound: (path: string, tried: string) => `path not found: ${path} (tried ${tried})`,
  /** @prose */
  clipboardWriteLog: "Terminal clipboard write failed",
  /** @prose */
  unstartedLog: (kind: string) => `Terminal ${kind} failed without a user start`,
  openLinkLog: "open link failed",
  terminal: sharedCopy.terminal,
  /** @prose */
  gpuTerminalLog: (command: string) => `Terminal ${command} failed.`,
  /** @prose */
  gpuTerminalFailed: "The GPU terminal could not start.",
  retryGpuTerminal: sharedCopy.retry,
  useStandardTerminal: "Use standard terminal",
} as const;
