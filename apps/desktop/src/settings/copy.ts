import type { Kind } from "@contracts/Kind";
import type { EngineWhy } from "@contracts/engines/EngineWhy";
import { clockTime, copy as sharedCopy, word, wordsOf } from "../sharedCopy";
import type { Capability } from "@contracts/extension/Capability";
import type { DecideVerdict } from "@contracts/extension_settings/DecideVerdict";
import type { EnginePick } from "@contracts/engines/EnginePick";
import type { LastAnswer } from "@contracts/extension_settings/LastAnswer";
import type { QuestionKey } from "./preferences";

const VERDICTS: Record<DecideVerdict, string> = { asks: "the Agent asks you something", reports: "the Agent asks nothing", approve: "allow", hold: "left for you", unsure: "not sure" };

const dayAndTime = (at: number) => new Date(at * 1000).toLocaleString("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit", hourCycle: "h23", numberingSystem: "latn" });

const dayMonth = (ms: number) => new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "short" });

const clockOf = (at: number) => clockTime.format(new Date(at * 1000));

const whenOf = (at: number, now: number) => {
  if (new Date(at * 1000).toDateString() === new Date(now * 1000).toDateString()) return `today ${clockOf(at)}`;

  return at - now > 6 * 86_400 ? dayMonth(at * 1000) : dayAndTime(at);
};

const untilOf = (at: number, now: number) => {
  const hours = Math.max(1, Math.ceil((at - now) / 3600));

  return hours > 48 ? `in ${Math.ceil(hours / 24)} days` : `in ${hours} ${hours === 1 ? "hour" : "hours"}`;
};

const startedOf = (count: number, since: number | null, now: number) => `${count} ${count === 1 ? word.agent : sharedCopy.agents} ${since === null || now * 1000 - since >= 7 * 86_400_000 ? "in 7 days" : `since ${dayMonth(since)}`}`;

export const copy = {
  adding: "Adding…",
  allowing: "Allowing…",
  allow: "Allow",
  added: "Now asks to:",
  addedList: (waiting: Capability[]) => waiting.map(wordsOf).join("; "),
  removing: sharedCopy.removing,
  discarding: sharedCopy.discarding,
  updating: "Updating…",
  settingsMachines: "Machines",
  settingsPhone: "Phone",
  settingsSharing: "Sharing",
  sharingRelay: "Relay URL",
  sharingRelayPlaceholder: "https://relay.example.com",
  sharingRelayHint: "Leave empty to use Tailscale's free relays. A Workstream already shared keeps the relay it started with.",
  phoneSwitch: "Answer from your phone",
  phoneSwitchHint: "Answer or start Agents from a phone on this network.",
  phoneAdd: "Add a phone",
  phoneFingerprint: (value: string) => `SHA-256 ${value}`,
  phoneScanStep: "Scan with the phone's camera. A phone that has done this before signs in at once.",
  phoneFirstPhone: "A first phone is walked through the steps by its page.",
  phoneCode: "Phone QR code",
  phoneExpired: "This code expired.",
  phoneNewCode: "New code",
  phoneDone: sharedCopy.done,
  phonesHeading: "Signed-in phones",
  noPhones: "No phone is signed in.",
  phoneOpen: (name: string) => `Has ${name} open`,
  phoneNothingOpen: "Nothing open",
  phoneSeen: (secs: number) => secs < 60 ? "Last seen just now" : secs < 3600 ? `Last seen ${Math.floor(secs / 60)} min ago` : secs < 86400 ? `Last seen ${Math.floor(secs / 3600)} h ago` : `Last seen ${Math.floor(secs / 86400)} d ago`,
  phoneFacts: sharedCopy.dotted,
  phoneSignOutLabel: (name: string) => `Sign out ${name}`,
  phoneSigningOut: "Signing out…",
  phoneCauseEnding: "turn this on again.",
  phoneFailed: "roundup couldn't finish that. Close Settings, open it again, then retry.",
  phoneAway: "roundup's background service isn't running. Restart roundup.",
  thisComputer: "This computer",
  machinesIntro: "Reach your other computers over ssh. Their terminals keep running.",
  machineConnected: (version: string) => `Connected · herdr ${version}`,
  machineNotConnected: "Not connected",
  noOtherMachines: "You have no other machines yet.",
  addMachine: "Add a machine",
  addMachineIntro: "herdr reaches it over your ssh. Its terminals keep running there.",
  sshConfigHosts: "Your ssh config",
  typeSshTarget: "Or type it",
  sshTargetLabel: "ssh address",
  sshTargetHint: "Use user@host, or a name from your ssh config.",
  addHostLabel: (name: string) => `Add ${name}`,
  add: "Add machine",
  machineOnline: "Online",
  machineOffline: "Offline",
  removeNamed: (name: string) => `Remove ${name}`,
  machineRemoveQuestion: (name: string) => ({ title: sharedCopy.removeQuestion(name), message: "roundup forgets this Machine. Its Agents show offline and nothing of roundup is deleted. Add it again to use it.", okLabel: sharedCopy.remove, cancelLabel: sharedCopy.keep }),
  machineUpdateLabel: (name: string) => `Update ${name}`,
  sshTargetPlaceholder: "user@host",
  thatMachine: "That machine",
  machineActionFailed: {
    add: (name: string) => `Couldn't add ${name}. Try again.`,
    remove: (name: string) => `Couldn't remove ${name}. Try again.`,
    update: (name: string) => `Couldn't update ${name}. Try again.`,
    list: () => "Couldn't get machines. Try again.",
  },
  installCoreCommand: sharedCopy.coreInstallCommand,
  coreNotInstalled: (host: string) => `herdr-core is not installed on ${host}`,
  installThenPath: "then put herdr-core on its ssh PATH",
  installCore: "Install herdr-core",
  installingCore: "Installing herdr-core…",
  installingCoreOn: (host: string) => `Installing herdr-core on ${host}…`,
  installCoreFailed: (host: string, cause: string) => cause === "" ? `Could not install on ${host}.` : `Could not install on ${host}: ${cause}`,
  coreNotOnPath: (host: string) => `herdr-core is installed on ${host} but ssh cannot find it.`,
  cancel: sharedCopy.cancel,
  retry: sharedCopy.retry,
  machineFailures: {
    name_taken: (name: string) => `Another machine already uses the name ${name}. Pick a different name.`,
    already_added: (name: string) => `${name} is already added.`,
    unreachable: (name: string) => `Couldn't reach ${name} over ssh. Check the name and that ssh works from this computer. Then try again.`,
    hc_missing: (name: string) => `herdr is not installed on ${name}. Install it there, then try again.`,
    incompatible: (name: string) => `${name} runs a herdr that roundup can't use. Update it there, then try again.`,
    machine_unknown: (name: string) => `${name} is not in your machine list any more. Reopen this page and try again.`,
    needs_update: (name: string) => `${name} needs a newer herdr. Use Update on its row.`,
    unavailable: () => "herdr is not ready. Try again in a moment.",
    invalid_params: () => "roundup and herdr don't agree on this request. Update roundup, then try again.",
    core_missing: () => "herdr is not installed on this computer. Install it, then reopen this page.",
    core_too_old: () => "The herdr on this computer is too old. Update it, then reopen this page.",
    core_closed: () => "herdr closed the connection. Try again.",
    core_silent: () => "herdr did not answer. Try again in a moment.",
    update_failed: (name: string) => `Couldn't update ${name}. Check that ssh to it works, then try again.`,
    this_mac: () => "This computer can't be removed or updated here.",
  },
  openProjectFirst: "Open a Project first",
  machinesNeedProject: "Open a Project to see its Machines.",
  settingsPads: sharedCopy.pads,
  defaultWidth: "Default width",
  defaultWidthHint: "Width used when a Pad opens expanded.",
  padWidths: sharedCopy.padWidths,
  automaticRenaming: "Automatic renaming",
  automaticRenamingHint: "Allow Agents to name themselves from their work.",
  automaticReports: "Automatic reports",
  automaticReportsHint: "Let Agents report roundup problems on their own. You send each report.",
  upToDate: "Up to date",
  saving: sharedCopy.saving,
  namingGuide: "Naming guide",
  namingGuideHint: "Guide Agent names. Save to apply.",
  namingGuideRefusal: "Enter a naming guide before saving.",
  settings: sharedCopy.settings,
  settingsBack: "← Back",
  settingsForward: sharedCopy.settingsForward,
  appearancePreview: "Appearance preview",
  appearancePreviewSample: "roundup — Agents, Terminals and Todos look like this.",
  settingsSearch: "Search settings",
  settingsNoResults: "No settings match.",
  settingsResults: "Search results",
  settingsPlace: (page: string, group: string) => page === group ? page : `${page} › ${group}`,
  groupPermissions: "Permissions",
  groupEngine: "Engine and model",
  groupNaming: "Naming",
  groupReports: sharedCopy.reports,
  groupFont: "Font",
  groupExperimental: "Experimental",
  groupQuickAdd: "Quick add",
  groupTheme: "Theme",
  groupFocus: "Focus",
  fontWeightHint: "How heavy Terminal text looks.",
  lineHeightHint: "Space between Terminal lines.",
  letterSpacingHint: "Space between Terminal characters.",
  interfaceScaleHint: "Size of text across roundup.",
  focusMarkersHint: "Mark the region that holds keyboard focus.",
  settingsUpdates: sharedCopy.updates,
  updateRoundup: "Update roundup",
  updateCore: "Update herdr-core",
  updateDownloading: (downloaded: number, total: number | null) => total === null ? "Downloading…" : `Downloading ${Math.round(downloaded / 1e6)} of ${Math.round(total / 1e6)} MB`,
  updateInstalling: "Installing…",
  earlierVersions: "Earlier versions",
  looking: "Looking…",
  noEarlierVersions: "No earlier versions.",
  devKeepsNewest: "The Dev channel keeps only the newest build.",
  earlierFailed: "Couldn't read the version list. Try again.",
  dataNewer: "Your data is newer than this version.",
  install: "Install",
  showMore: sharedCopy.showMore,
  earlierDate: (iso: string) => {
    const day = new Date(iso);

    return day.toLocaleDateString(undefined, { month: "short", day: "numeric", year: day.getUTCFullYear() === new Date().getFullYear() ? undefined : "numeric", timeZone: "UTC" });
  },
  goBack: "Go back",
  goBackTitle: (version: string) => `Go back to ${version}?`,
  goBackBody: "Your Agents keep running through it. roundup reopens on the older version.",
  updateName: sharedCopy.updateName,
  updateNotFound: "Not found",
  updateReady: (version: string, keeps: string) => `${version} is ready. Your ${keeps} keep running through it.`,
  updateKeepsTerminals: sharedCopy.terminals,
  lookForUpdates: "Look for updates",
  lookForUpdatesHint: "roundup looks for both every hour and tells you in the corner.",
  updatesOff: "Updates are off. Turn on Look for updates to see new versions.",
  checkForUpdates: "Check for updates",
  checkingForUpdates: sharedCopy.checking,
  updateCheckFailed: "Couldn't reach the update feed. Try again.",
  updateRoundupHint: "Installs the new version and reopens roundup.",
  updateFailures: {
    unreachable: "Couldn't reach the update server. Check your connection.",
    no_build: "There is no build for this Mac yet. Try again later.",
    replaced: "That build was replaced. Try again in a few minutes.",
    broke_off: "The download broke off. Press Update roundup again.",
    refused: "The server refused the download. Try again later.",
    signature: "The download failed its signature. Try again later.",
    not_installed: "Couldn't install the update. Press Update roundup again.",
  },
  updateFailed: "Couldn't update roundup. Press Update roundup again.",
  updateCoreHint: "Runs herdr-core update.",
  roundup: sharedCopy.roundup,
  herdrCore: sharedCopy.herdrCore,
  permissionHint: "Choose permissions for new Agents.",
  /** @prose */
  engineHint: "Automatic picks one for each start.",
  /** @prose */
  modelHint: "The engine's own default.",
  fontFamilyHint: "Choose Default to use the bundled font.",
  fontSizeHint: "Default text size for Terminals.",
  quickAddHint: "Open quick add while roundup is in front.",
  quickAddAnywhere: "Quick add from any app",
  quickAddAnywhereHint: "Open quick add in every app. Off until you pick a shortcut.",
  none: "None",
  setByFile: (file: string) => `Set by ${file}; edit the file to change it.`,
  modeHint: "Use a light, dark or system appearance.",
  model: "Model",
  reset: "Reset",
  dontAskAgain: sharedCopy.dontAskAgain,
  iconNamesHide: "Hide",
  iconNamesOnce: "Show once",
  iconNamesAlways: "Always show",
  iconNamesLabel: "Icon names",
  askAgainHeading: "Actions that no longer ask",
  askAgain: "Ask again",
  askAgainName: (action: string) => `Ask again: ${action}`,
  askAgainActions: {
    "close-terminal": "Close a Terminal that is still running",
    "new-terminal-again": "Open a Terminal again after an unclear result",
    "new-workstream-again": "Start a Workstream again after an unclear result",
    "close-project": "Close a Project and stop its Agents",
    "rail-confirm": "Stop, restart or remove anything in the Rail",
  } satisfies Record<QuestionKey, string>,
  /** @prose */
  noSettingsPage: (page: string) => `There is no Settings page "${page}".`,
  /** @prose */
  noSettingsControl: (control: string, page: string) => `There is no control "${control}" on the ${page} page.`,
  settingsAgents: sharedCopy.agents,
  settingsEngines: "Engines",
  enginesDescription: "Which engines start new Agents, and how much each has left.",
  /** @prose */
  enginesStart: (label: string) => `Your next Agent starts on ${label}`,
  /** @prose */
  enginesNone: "No engine can start an Agent",
  /** @prose */
  enginesWhy: (pick: EnginePick, now: number) => {
    const { why, label } = pick;

    switch (why.kind) {
      case "first": return `First in your order, with ${why.remaining_pct}% left.`;
      case "unread": return "First in your order. Its limit is not read yet.";
      case "failed": return "First in your order. roundup can't tell how much it has left right now.";
      case "signedOut": return "First in your order, but not signed in.";
      case "skipped": return `${why.label} ${why.reserved ? "has under 5%" : "is out"} until ${whenOf(why.until, now)}, so ${label} is next in your order.`;
      case "free": return "Every plan is out. Its free models have no limit.";
    }
  },
  /** @prose */
  enginesWait: (label: string, back: number, now: number) => `New Agents wait for ${label}, back ${whenOf(back, now)}, ${untilOf(back, now)}.`,
  /** @prose */
  enginesAllOff: "Every engine is off. Turn one on below.",
  /** @prose */
  enginesNoneInstalled: "No engine is installed. Install one below.",
  /** @prose */
  enginesTakesOver: (label: string) => `${label} takes over when it runs out.`,
  enginesOrder: "Your order",
  /** @prose */
  enginesOrderHint: "The first one that can take work starts your next Agent. Drag to change it.",
  enginesRead: (at: number | null) => at === null ? copy.enginesNotRead : `Read ${clockOf(at)}`,
  enginesReadAgain: "Read limits again",
  enginesReadingNow: "Reading limits…",
  enginesNextTag: sharedCopy.next,
  /** @prose */
  enginesStarted: (count: number | null, since: number | null, now: number) => count === null ? "Agent count not known" : startedOf(count, since, now),
  enginesLeft: (pct: number) => `${Math.round(pct)}% left`,
  enginesOut: "Out",
  enginesResets: (at: number, now: number) => `resets ${whenOf(at, now)}`,
  enginesBack: (at: number, now: number) => `back ${whenOf(at, now)}`,
  enginesReadAt: (at: number) => `at ${clockOf(at)}`,
  enginesNotRead: "Not read yet",
  enginesReading: sharedCopy.reading,
  enginesNotKnown: "Not known",
  /** @prose */
  enginesSkipped: "Skipped while it is out",
  /** @prose */
  enginesReserved: "Skipped: the last 5% is kept for other work",
  /** @prose */
  enginesGroupOut: (label: string) => `${label.split(",")[0]} is out, the rest can start`,
  /** @prose */
  enginesRunsOut: (at: number, now: number) => `Runs out about ${whenOf(at, now)}`,
  enginesOff: sharedCopy.off,
  enginesNotInstalled: "Not installed",
  enginesSignedOut: "Not signed in",
  enginesFailed: (cause: string) => `Couldn't read: ${cause}`,
  /** @prose */
  enginesFree: "No limit. Used when nothing else can start.",
  enginesMove: sharedCopy.moveItem,
  enginesMoved: (label: string, place: number, of: number) => `${label} moved to ${place} of ${of}.`,
  enginesSwitch: (label: string) => `${label} on`,
  enginesMore: (label: string) => `More about ${label}`,
  enginesLess: (label: string) => `Less about ${label}`,
  /** @prose */
  enginesSignIn: (label: string) => `Sign in to ${label} in a Terminal`,
  /** @prose */
  enginesInstall: (label: string) => `How to install ${label}`,
  enginesPace: "Pace",
  /** @prose */
  enginesPaceLasts: "Lasts until it resets",
  /** @prose */
  enginesPaceShort: (at: number, reset: number, now: number) => `Out about ${whenOf(at, now)}, resets ${whenOf(reset, now)}`,
  enginesStartedHere: "Started here",
  enginesModels: "Models",
  enginesFix: { install: "install", signIn: "signIn" } as const,
  enginesModelList: (models: readonly string[]) => models.join(", "),
  enginesAccount: "Account",
  /** @prose */
  enginesAccountLine: (signedIn: boolean | null, plan: string, free: boolean) => free ? `${plan}, no sign-in needed` : signedIn === null ? plan : signedIn ? `Signed in, ${plan}` : copy.enginesSignedOut,
  settingsProject: sharedCopy.worktrees,
  settingsProjectPage: "Project",
  categoryAgents: sharedCopy.agents,
  categoryProject: (name: string) => `Project · ${name}`,
  categoryLook: "Look and type",
  categoryDevices: "Other devices",
  categoryAppExtensions: (count: number) => `Extensions · everywhere (${count})`,
  categoryProjectExtensions: (project: string, count: number) => `Extensions · ${project} (${count})`,
  categoryRoundup: sharedCopy.roundup,
  settingsTerminal: sharedCopy.terminal,
  settingsEditor: sharedCopy.editor,
  codeEditor: "Code editor",
  codeEditorHint: "Opens the text files you click in Terminals, changes and the Rail.",
  editorAutomatic: sharedCopy.automatic,
  gpuTerminal: "Experimental GPU terminal",
  gpuTerminalHint: "Use the native GPU renderer for new Terminals. Restart roundup after you change it.",
  oneEngine: "Experimental Terminal views",
  oneEngineHint: "Draw only the Terminal rows you see, to use less memory. Restart roundup after you change it.",
  settingsShortcuts: "Shortcuts",
  settingsAppearance: "Appearance",
  settingsAlerts: sharedCopy.alerts,
  working: sharedCopy.working,
  blocked: sharedCopy.blocked,
  needsYou: sharedCopy.needsYou,
  error: sharedCopy.error,
  done: sharedCopy.done,
  choiceLabels: { alert: "Alert", sound: "Sound", badge: "Dock badge" },
  permissionMode: "Permission mode",
  permissionDefault: "Claude Code default",
  /** @prose */
  permissionAsk: "Ask for each tool",
  settingsDefault: sharedCopy.defaultChoice,
  permissionEdits: "Accept edits",
  permissionPlan: "Plan",
  permissionAuto: "Auto",
  engine: sharedCopy.engine,
  modelDefault: "Use the default",
  fontFamily: "Font family",
  fontSize: "Font size",
  fontSizeRefusal: (min: number, max: number) => `Choose a font size from ${min} to ${max}.`,
  quickAddTodo: "Quick add Todo",
  recordingMark: "●",
  recordShortcut: "Press a shortcut",
  /** @prose */
  keysUnknownAction: (name: string) => `${name} is not an action.`,
  /** @prose */
  keysSharedPress: (press: string, other: string) => `${press} is also the key of ${other}.`,
  shortcutModifier: "Add ⌘, ⌥ or ⌃",
  shortcutCommand: "Add ⌘",
  findKey: "Find a key",
  saveToFile: "Save to file…",
  chordIs: (chord: string, action: string) => `${chord} is ${action}`,
  chordFree: (chord: string) => `${chord} is free`,
  shortcutTerminal: (chord: string) => `${chord} belongs to the Terminal`,
  quitApp: "Quit roundup",
  hideApp: "Hide roundup",
  spotlight: "Spotlight",
  switchApps: "Switch apps",
  modeDark: "Dark",
  modeLight: "Light",
  modeSystem: "System",
  discardSettingsEdit: (label: string) => `Discard ${label} edit`,
  settingsConflict: "Settings were changed elsewhere. Your edit is kept. Compare or discard it.",
  terminalPreview: "Terminal preview",
  previewApp: sharedCopy.roundup,
  previewTop: "┌────────┬────────┐",
  previewRow: "│ ░▒▓█   │ ready  │",
  previewBottom: "└────────┴────────┘",
  previewResult: "tests passed",
  interfaceSample: "A",
  interfaceSmall: "Small",
  interfaceLarge: "Large",
  fontWeight: "Font weight",
  lineHeight: "Line height",
  letterSpacing: "Letter spacing",
  interfaceScale: "Interface text size",
  focusMarkers: "Show focus markers",
  numericRefusal: (label: string, min: number, max: number) => `${label} must be a number from ${min} to ${max}. Enter a value in this range.`,
  worktreesGroup: sharedCopy.worktrees,
  checkField: "Check before landing",
  checkPlaceholder: "just check",
  /** @prose */
  checkHint: "The command roundup runs in a Worktree before it lands the changes on the base branch. Landing waits until it passes; empty means Landing is refused.",
  /** @prose */
  worktreesSwitch: "Give each Agent its own Worktree",
  /** @prose */
  worktreesSwitchHint: "Agents work on a copy of the repo and land their changes when done.",
  fontDefault: "Default (Fira Code)",
  textHint: "Enter to save",
  /** @prose */
  numberHint: "A whole number, 1 or more.",
  capRefusal: "Enter a whole number, 1 or more.",
  allExtensions: "All extensions",
  extensionLoading: "Loading…",
  /** @prose */
  extensionNotLoaded: "This extension is not loaded yet. Open this page again in a moment.",
  /** @prose */
  /** @prose */
  extensionUnread: "Its settings could not be read.",
  availableExtensions: "Available",
  addSource: "Extension source",
  addExtension: "Add extension",
  addingExtension: "Adding extension…",
  cancelAdd: sharedCopy.cancel,
  updateExtension: "Update extension",
  updatingExtension: "Updating extension…",
  removeExtension: sharedCopy.remove,
  resetExtension: "Reset extension",
  extensionSource: { bundled: "Bundled", installed: "Installed" },
  extensionShadowed: "Not used",
  extensionFacts: (...parts: (string | null | undefined)[]) => parts.filter(Boolean).join(" · "),
  lastAnswer: (last: LastAnswer) => {
    if (last.state === "unasked") return "No answer yet";

    const at = new Date(last.at);
    const today = at.toDateString() === new Date().toDateString();
    const when = today ? clockTime.format(at) : `${at.toLocaleDateString("en-GB", { month: "short", day: "numeric" })}, ${clockTime.format(at)}`;

    return last.state === "answered"
      ? copy.extensionFacts(`Last answer ${when}`, last.point, VERDICTS[last.verdict], `${(last.ms / 1000).toFixed(1)} s`)
      : copy.extensionFacts(`Last error ${when}`, last.point, last.cause);
  },
  addTitle: (name: string) => `Add ${name}?`,
  addMessage: (source: string, version: string | null | undefined, asks: string) => `It comes from ${source}${version ? `, version ${version}` : ""}.\n${asks ? `It asks to: ${asks}.` : "It asks for no capability."}`,
  updateTitle: (name: string) => `Update ${name}?`,
  updateMessage: (version: string | null | undefined, added: string) => `${version ? `It is version ${version}. ` : ""}${added ? `It now also asks to: ${added}.` : "It adds no capability."}`,
  removeTitle: sharedCopy.removeQuestion,
  removeMessage: "Its settings, approval and key are deleted. Files outside roundup stay.",
  resetTitle: (name: string) => `Reset ${name}?`,
  resetMessage: "Its settings, approval and key are deleted. It stays listed, off.",
  secretSave: sharedCopy.save,
  secretSaving: sharedCopy.saving,
  secretSet: "Set",
  secretNotSet: "Not set",
  secretAdd: "Add key",
  secretHint: (name: string) => `roundup keeps it in the Keychain. It reads it only when ${name} runs.`,
  headerName: "Header name",
  headerValue: "Header value",
  commandWaits: "Waits for Allow",
  storageRetry: sharedCopy.storageRetry,
  draftRetention: sharedCopy.draftRetention,
  close: sharedCopy.close,
  captureATodo: sharedCopy.captureATodo,
  save: sharedCopy.save,
} as const;

export const stateLabel = (state: Exclude<Kind, "idle">): string =>
  ({ working: copy.working, blocked: copy.blocked, "needs-you": copy.needsYou, error: copy.error, done: copy.done })[state];
