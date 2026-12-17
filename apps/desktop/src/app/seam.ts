import pRetry from "p-retry";
import * as v from "valibot";
import type { RpcErrorData } from "@contracts/RpcErrorData";
import type { IdleEvidence } from "../perf/idle.ts";
import type { SubscribeParams } from "@contracts/SubscribeParams";
import type { Event as DaemonEvent } from "@contracts/Event";
import type { ForkColour } from "@contracts/data/ForkColour";
import type { RpcMethodName, RpcMethods } from "@contracts/methods";

/** Hand-written App seam types (`scenarios/app.md`), not generated from Rust, so the adapter parses them. */
export const projectSchema = v.object({ name: v.string(), path: v.string() });

/** U3813: a native command with its captured selected Project. */
export const projectPageSchema = v.object({ path: v.string(), command: v.string() });

/** One entry of `projects`, in tab order (S8): `running` is false once that Project's Daemon exited. */
export const listedProjectSchema = v.object({ name: v.string(), path: v.string(), running: v.boolean() });

const daemonExitSchema = v.object({
  code: v.nullable(v.number()),
  /** Omitted only after automatic recovery is exhausted. */
  recovery: v.optional(v.picklist(["waiting", "connecting"])),
  cause: v.optional(v.string()),
});

/** The `daemon-exited` event, which names the Project whose Daemon ended (S8). */
export const daemonExitedSchema = v.object({ path: v.string(), ...daemonExitSchema.entries });

export type ListedProject = v.InferOutput<typeof listedProjectSchema>;

const updateRowSchema = v.object({ version: v.string(), ready: v.nullable(v.string()) });

/** U7208d: what `updates` answers and `updates-changed` carries. `roundup` is `null` on a build with no update feed and `core` when no herdr-core runs; `ready` is the newer version, if any. */
export const updateFactsSchema = v.object({ roundup: v.nullable(updateRowSchema), core: v.nullable(updateRowSchema) });

/** U7208b: the `update-progress` event, sent only while `install_update` runs. `total` is `null` when the feed gives none. */
export const updateProgressSchema = v.object({ downloaded: v.number(), total: v.nullable(v.number()), stage: v.picklist(["downloading", "installing"]) });

export type UpdateProgress = v.InferOutput<typeof updateProgressSchema>;

export type UpdateFacts = v.InferOutput<typeof updateFactsSchema>;

/** U10408a: one earlier Stable version `earlier_versions` answers, newest first. `date` is `YYYY-MM-DD`; `dataNewer` is true when the App's data is ahead of that build (U10408f). */
export const earlierVersionsSchema = v.array(v.object({ version: v.string(), date: v.string(), dataNewer: v.boolean() }));

export type EarlierVersion = v.InferOutput<typeof earlierVersionsSchema>[number];

/** U7208f: the page `open-app-settings` names; no payload opens App Settings as it was. */
export const appSettingsPageSchema = v.nullish(v.literal("updates"));

export type AppSettingsPage = NonNullable<v.InferOutput<typeof appSettingsPageSchema>>;

export type DaemonExited = v.InferOutput<typeof daemonExitedSchema>;

export type Project = v.InferOutput<typeof projectSchema>;

export type DaemonExit = v.InferOutput<typeof daemonExitSchema>;

/** Native requests are delivered once after the main consumer is ready; links remain opaque. */
export const nativeOpenSchema = v.variant("kind", [
  v.object({ kind: v.literal("project"), path: v.string() }),
  v.object({ kind: v.literal("link"), url: v.string() }),
]);

export type NativeOpen = v.InferOutput<typeof nativeOpenSchema>;

export type Unsubscribe = () => void;

/** One step of a File drop: `x` and `y` in CSS pixels of the webview; `paths` absolute, empty unless `phase` is `drop`. */
export type FileDrop = { phase: "over" | "drop" | "leave"; paths: string[]; x: number; y: number };

/** U6372a: an installed code editor: its bundle id and its name. */
export type EditorChoice = { id: string; name: string };

/** What Cmd+click on a Terminal's link asks the App to open (U365): a web link, or an absolute path with the line it was printed with. */
export type OpenTarget = { kind: "url"; url: string } | { kind: "path"; path: string; line: number | null };

/** U2694a: one item of a native menu. Both menus use one-step accelerators and separate sequence hints; adjacent context groups receive native separators. Project groups are create, navigate and views. `children` makes a native submenu in either menu. */
export type MenuItem = { id: string; label: string; shortcut?: string; group?: string; checked?: boolean; enabled: boolean; children?: MenuItem[] };

/** The image types `savePastedImage` accepts (U418); the file's extension follows the type. */
export const PASTED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"] as const;

/** An image read from the clipboard: its type and exactly its bytes. */
export type PastedImage = { type: (typeof PASTED_IMAGE_TYPES)[number]; bytes: Uint8Array };

/** One message of a Terminal's output stream: the next bytes exactly as the program wrote them, or the range `from..to` that was not delivered (the stream resumes at `to`). */
export type OutputMessage = Uint8Array | { gap: { from: number; to: number } };

/** `offset` is the position of the first byte the stream delivers. `release` ends only this subscription; after it the listener is never called. */
export type OutputSubscription = { offset: number; release(): Promise<void>; consumed(offset: number): void };

/** NA6: a request line the Daemon relays to the App, and the line the App answers it with. */
export const actionRequestSchema = v.variant("method", [
  v.object({ id: v.number(), method: v.literal("action.list"), params: v.optional(v.nullable(v.object({}))) }),
  v.object({ id: v.number(), method: v.literal("action.run"), params: v.object({ name: v.string(), args: v.array(v.object({ key: v.string(), value: v.string() })) }) }),
  v.object({ id: v.number(), method: v.literal("link.read"), params: v.object({ url: v.string() }) }),
  v.object({ id: v.number(), method: v.literal("project.open"), params: v.object({ path: v.string(), machine: v.optional(v.string()), source: v.string(), agent: v.nullable(v.object({ id: v.string(), name: v.string() })) }) }),
  v.object({ id: v.number(), method: v.literal("project.start"), params: v.object({ kind: v.picklist(["agent", "workstream", "mode"]), name: v.string(), prompt: v.string(), path: v.string(), source: v.string(), agent: v.object({ id: v.string(), name: v.string() }) }) }),
  v.object({ id: v.number(), method: v.literal("project.todoUpdate"), params: v.object({ id: v.number(), title: v.nullable(v.string()), body: v.nullable(v.string()), path: v.string(), source: v.string(), agent: v.object({ id: v.string(), name: v.string() }) }) }),
  v.object({ id: v.number(), method: v.literal("project.todoAssign"), params: v.object({ id: v.number(), owner: v.nullable(v.union([v.string(), v.object({ kind: v.picklist(["user", "agent", "ext"]), id: v.string(), parent: v.nullable(v.string()) })])), path: v.string(), source: v.string(), agent: v.object({ id: v.string(), name: v.string() }) }) }),
]);

export type ActionRequest = v.InferOutput<typeof actionRequestSchema>;

/** A request the App answers by opening a Project, then acting in it (A5765, X9480). */
export type ProjectRequest = Extract<ActionRequest, { method: `project.${string}` }>;

export const isProjectRequest = (request: ActionRequest): request is ProjectRequest => request.method.startsWith("project.");

export type ActionReply = { jsonrpc: "2.0"; id: number; result: object } | { jsonrpc: "2.0"; id: number; error: { code: number; message: string } };

/** The calls into one Project's Daemon, bound to its path (S8); regions use only these and the choosers. */
export type ProjectCalls = {
  rpc<M extends RpcMethodName>(
    method: M,
    params: RpcMethods[M]["params"],
  ): Promise<RpcMethods[M]["result"]>;
  /**
   * Every Event the Project's Daemon emits from now on arrives at `onEvent`, in the Daemon's order; with `after`, every saved Event numbered above it arrives first; with `kept`, every Event still kept arrives first (D11).
   * Resolves the Daemon's `head`, the highest Event number saved when it accepted.
   */
  subscribe(onEvent: (event: DaemonEvent) => void, params?: SubscribeParams): Promise<number>;
  /** NA6: registers this window as the Project's action answerer; each request line the Daemon relays goes to `answer`, whose line goes back. */
  serveActions?(answer: (request: ActionRequest) => Promise<ActionReply>, invalidated?: () => void): Promise<void>;
  /** Delivers the raw output of the Terminal `id`, and of no other, to `listener` in order; a second call for the same Terminal replaces the first. Rejects NOT_FOUND for an unknown or exited Terminal. */
  selectOutput(id: string, listener: (message: OutputMessage) => void): Promise<OutputSubscription>;
};

/** All Tauri commands, including the R24 feature-only command; M5 checks each has a tool or a reason. Normal-build exclusion is probed separately. */
export const SEAM_COMMANDS = [
  "ask_removal",
  "ask_question",
  "plugin:capture-panel|control",
  "native_open",
  "projects",
  "recent_projects",
  "claude_binary",
  "opencode_binary",
  "gh_status",
  "record_idle_evidence",
  "state_alert",
  "set_menu_bar",
  "select_project_menu",
  "open_project",
  "canonical_project_path",
  "close_project",
  "exit_for_update",
  "updates",
  "install_update",
  "earlier_versions",
  "install_earlier_version",
  "update_core",
  "check_updates",
  "look_for_updates",
  "feedback_facts",
  "fork_branch",
  "fork_colour",
  "fork_make",
  "fork_list",
  "fork_rename",
  "fork_recolour",
  "rename_project",
  "rpc",
  "link_read",
  "subscribe",
  "action_serve",
  "action_answer",
  "terminal_output",
  "terminal_output_consumed",
  "terminal_output_stop",
  "open_target",
  "open_in_editor",
  "list_editors",
  "save_pasted_image",
  "save_dropped_image",
  "plugin:clipboard-manager|write_text",
  "show_context_menu",
  "plugin:window-bar|set_window_title",
  "plugin:window-bar|native_material",
  "plugin:window-bar|webview_data_path",
  "plugin:window-bar|drag_window",
  "plugin:window-bar|zoom_window",
] as const;

/** U3787f: the panel displays the main window's Capture owner; it stores no drafts. */
export const captureStateSchema = v.object({
  session: v.string(), sequence: v.number(), text: v.string(), owner: v.string(), home: v.string(),
  recovered: v.array(v.object({ revision: v.string(), text: v.string(), status: v.string(), label: v.string() })),
  retention: v.boolean(), failure: v.nullable(v.string()), mode: v.picklist(["dark", "light"]),
});

export const captureActionSchema = v.variant("kind", [
  v.object({ kind: v.literal("ready") }),
  v.object({ kind: v.literal("edit"), session: v.string(), sequence: v.number(), text: v.string() }),
  v.object({ kind: v.literal("file"), session: v.string(), sequence: v.number(), text: v.string(), keepOpen: v.boolean() }),
  v.object({ kind: v.literal("dismiss"), session: v.string() }),
  v.object({ kind: v.literal("discard"), session: v.string() }),
  v.object({ kind: v.literal("copy"), session: v.string(), revision: v.string() }),
  v.object({ kind: v.literal("discard-revision"), session: v.string(), revision: v.string() }),
  v.object({ kind: v.literal("retry"), session: v.string() }),
]);

export type CaptureState = v.InferOutput<typeof captureStateSchema>;

export type CaptureAction = v.InferOutput<typeof captureActionSchema>;

export type CapturePort = {
  configure(press: string | null): Promise<void>;
  show(): Promise<void>;
  dismiss(): Promise<void>;
  publish(snapshot: CaptureState): Promise<void>;
  act(action: CaptureAction): Promise<void>;
  onRequested(listener: () => void): Unsubscribe;
  onAction(listener: (action: CaptureAction) => void): Unsubscribe;
  /** `registered` runs once the listener is live, so a snapshot requested then always reaches it. */
  onState(listener: (snapshot: CaptureState) => void, registered?: () => void): Unsubscribe;
};

/** A captured system question with complete consequences and named affirmative/cancel buttons. */
export type RemovalAnswer = "this" | "all" | "cancel";

export type RemovalQuestion = { title: string; message: string; thisLabel: string; allLabel: string; cancelLabel: string };

/** `suppressible` is the label of a \"Don't ask again\" choice; the answer says whether it was ticked on a confirm. */
export type NativeQuestion = { title: string; message: string; okLabel: string; cancelLabel: string; suppressible?: string };

/** A bare boolean is a native question that offered no choice. */
export type NativeAnswer = boolean | { accepted: boolean; suppressed: boolean };

const nativeAnswerSchema = v.union([
  v.pipe(v.boolean(), v.transform(accepted => ({ accepted, suppressed: false }))),
  v.object({ accepted: v.boolean(), suppressed: v.boolean() }),
]);

/** The one shape callers branch on. */
export const answerOf = (answer: NativeAnswer): { accepted: boolean; suppressed: boolean } => v.parse(nativeAnswerSchema, answer);

/** The Tauri commands of `scenarios/app.md` and `scenarios/project-tabs.md`, plus the macOS choosers and the Dock badge; the only door from the webview to Tauri. */
export const claudeBinarySchema = v.object({ path: v.string(), version: v.string() });

export const ghStatusSchema = v.object({ signedIn: v.boolean() });

export const opencodeBinarySchema = v.object({ path: v.string(), version: v.string() });

/** U5502/U5503: both native menus retain original identities and surface Dock failures. */
export const menuBarActionSchema = v.variant("kind", [
  v.object({ kind: v.literal("agent"), path: v.string(), agent: v.string() }),
  v.object({ kind: v.literal("terminal"), path: v.string(), terminal: v.string() }),
  v.object({ kind: v.literal("open") }),
  v.object({ kind: v.literal("failure"), message: v.string() }),
]);

export type MenuBarAction = v.InferOutput<typeof menuBarActionSchema>;

export type MenuBar = {
  mark: "waiting" | "ready" | "empty";
  entries: { label: string; subtitle?: string; state?: "needs-you" | "error" | "ready"; head?: true; action: Exclude<MenuBarAction, { kind: "failure" }> | null; since?: number }[];
  dock: MenuBar["entries"];
};

/** FS5979d: what the Fork sheet keeps of one Project: `key` is the Project's folder, which the host turns into `data.fork`'s key. */
export type ForkPick = { key: string; agents: "all" | "none" | string[] };

export type StateAlert = { agent: string; title: string; body: string; alert: boolean; sound: boolean };

/** U7210b, FB12: the App's versions, as the `feedback_facts` command answers. The App takes no shot, so macOS asks for no Screen Recording grant. */
export const feedbackFactsSchema = v.object({ version: v.string(), commit: v.string(), macos: v.string() });

export type FeedbackFacts = v.InferOutput<typeof feedbackFactsSchema>;

export const stateAlertClickedSchema = v.object({ agent: v.string() });

/** AI7152e: one Fork under `$ROUNDUP_HOME/forks`; `collides` names the other App it collides with. */
export type ForkListed = { path: string; name: string; colour: ForkColour; collides: string | null };

export type App = {
  recentProjects(): Promise<string[]>;
  claudeBinary(): Promise<v.InferOutput<typeof claudeBinarySchema> | null>;
  opencodeBinary(): Promise<v.InferOutput<typeof opencodeBinarySchema> | null>;
  /** S6b: whether `gh auth status` exits 0; `null` when no `gh` answers. */
  ghStatus(): Promise<v.InferOutput<typeof ghStatusSchema> | null>;
  /** Initial macOS accent and later preference changes; null selects the Radix fallback. */
  capture?: CapturePort | undefined;
  onNativeOpen?: ((listener: (request: NativeOpen) => void, fail?: (cause: string) => void) => Unsubscribe) | undefined;
  /** R24 measurement builds alone provide this bounded native evidence sink. */
  recordIdleEvidence?: ((record: IdleEvidence) => Promise<void>) | undefined;
  /** U3560a: write exactly this text to the native clipboard; rejects with the platform cause. */
  writeClipboardText(text: string): Promise<void>;
  /** A system alert; false (including Escape) authorizes nothing. Plugin failure rejects as RpcError. */
  ask(question: NativeQuestion): Promise<NativeAnswer>;
  askRemoval(question: RemovalQuestion): Promise<RemovalAnswer>;
  /** The open Projects in tab order. */
  projects(): Promise<ListedProject[]>;
  openProject(path: string): Promise<Project>;
  /** LK6: `link.read` of `url` on the Project's Daemon as an outside caller, for a read another Project asked of the App. */
  linkRead?(path: string, url: string): Promise<object>;
  /** Resolves filesystem aliases without opening a Project or changing its saved path. */
  canonicalProjectPath(path: string): Promise<string>;
  /** Ends the Project's Daemon and its Agents and Terminals. */
  closeProject(path: string): Promise<void>;
  /** Stores `name` for the Project; an empty name returns it to its folder's name (S10). */
  /** With a captured authoritative name `base`, atomically refuse CONFLICT if it changed; omission authorizes an unconditional rename. */
  renameProject(path: string, name: string, base?: string): Promise<Project>;
  /** Resolves `null` when the user cancels the macOS chooser. */
  chooseProjectPath(): Promise<string | null>;
  /** The macOS save chooser, with `suggestedName` filled in; resolves `null` on cancel. */
  chooseSavePath(suggestedName: string): Promise<string | null>;
  /** Shows `count` on the Dock icon; zero clears the badge. */
  setDockBadge(count: number): Promise<void>;
  /** U5502/U5503: replaces both passive native menus and the template mark; never activates the window. */
  setMenuBar(menu: MenuBar): Promise<void>;
  /** Restores and focuses the window after its menu selection has been applied. */
  showWindow(): Promise<void>;
  /** U5502/U5503: native actions request opening; native failures only report their cause. */
  onMenuBarAction(listener: (action: MenuBarAction) => void): Unsubscribe;
  /** U5232f: shows one macOS banner naming the Agent when `alert`, plays one system sound when `sound`; both false rejects INVALID_PARAMS, a refused permission rejects FORBIDDEN with its cause (and a sound still plays). */
  stateAlert(alert: StateAlert): Promise<void>;
  /** U5232e: a click on a State alert's banner; the window is already in front. */
  onStateAlertClicked(listener: (agent: string) => void): Unsubscribe;
  /** Writes the full native title of the current window; a native failure rejects as RpcError. */
  setWindowTitle(title: string): Promise<void>;
  /** Requests a native drag of the current window; rejects as RpcError on failure. */
  dragWindow(): Promise<void>;
  /** Toggles native zoom of the current window; rejects as RpcError on failure. */
  zoomWindow(): Promise<void>;
  /** U7210b, FB12: reads the App's version (the release's), commit and macOS. */
  feedbackFacts?(): Promise<FeedbackFacts>;
  /** Opens a web link in the default browser, or an absolute path: a text file in the code editor `editor` (a bundle id; absent is `Automatic`, U6372b), any other in its default app (a folder in Finder). Rejects NOT_FOUND for a missing path and FORBIDDEN for a scheme but http and https (U365). */
  openTarget(target: OpenTarget, editor?: string): Promise<void>;
  /** Opens the absolute directory or file `path` in the user's code editor, a file at `line` when the editor takes one (U429, U2539c). Rejects NOT_FOUND for a missing path or when no editor is found, and CONFLICT for a relative path. */
  openInEditor(path: string, line?: number, editor?: string): Promise<void>;
  /** U6372a: the code editors of Settings' choice that LaunchServices finds installed, in list order. */
  listEditors(): Promise<EditorChoice[]>;
  /** U7208d: the versions of roundup and herdr-core, and the newer ones ready. */
  updates(): Promise<UpdateFacts>;
  /** U7208g: reads both update feeds now, as the hourly look does, and sends `updates-changed`. Rejects naming the failure when a read failed. */
  checkUpdates(): Promise<void>;
  /** U7208h: tells the App whether to look for versions at launch and each hour; On looks at once, Off clears what was ready. */
  lookForUpdates(on: boolean): Promise<void>;
  /** U7208b: installs the ready roundup version, leaves every Daemon and relaunches. Rejects with the cause, changing nothing, when it cannot. */
  installUpdate(): Promise<void>;
  /** U10408a: the Stable versions older than the installed one, newest first. Rejects naming the failure when the list cannot be read. */
  earlierVersions(): Promise<EarlierVersion[]>;
  /** U10408d: installs exactly `version` as `installUpdate` does, leaves every Daemon and relaunches. Rejects as `installUpdate` does, and with `INTERNAL` `data_newer` for a version whose build is older than the App's data (U10408f). */
  installEarlierVersion(version: string): Promise<void>;
  /** U7208c: runs `herdr-core update` and resolves the facts it left. Rejects with the last line the program printed when it fails. */
  updateCore(): Promise<UpdateFacts>;
  /** U7208b: how far `installUpdate` has come, as the updater reports it. */
  onUpdateProgress(listener: (progress: UpdateProgress) => void): Unsubscribe;
  /** U7208d: the App looked for newer versions again; the facts it left. */
  onUpdatesChanged(listener: (facts: UpdateFacts) => void): Unsubscribe;
  /** Saves a pasted image as a new file in the OS cache folder and resolves its absolute path (U418). Rejects FORBIDDEN for another type or bytes over 20 MiB, and writes nothing then. */
  savePastedImage(image: PastedImage): Promise<string>;
  /** Copies a dropped image file (png, jpg, jpeg, gif, webp) into the same cache folder and resolves the copy's absolute path (U7659a). Rejects FORBIDDEN for another extension, a directory or a file over 20 MiB, and writes nothing then. */
  saveDroppedImage(path: string): Promise<string>;
  /** Pops the macOS system menu at `x`, `y` (window CSS pixels) and resolves the chosen item's id, or `null` when it closes with no choice (U2694a). */
  showContextMenu(items: MenuItem[], x: number, y: number): Promise<string | null>;
  /** Reports the window's native File drop, which Tauri takes before the webview sees a DOM `drop`. */
  onFileDrop(listener: (drop: FileDrop) => void): Unsubscribe;
  /** Synchronizes native Project-menu availability with the selected tab. */
  selectProjectMenu(path: string | null, items?: MenuItem[]): Promise<void>;
  /** Native commands carry the selected Project captured by the host at activation. */
  onProjectPage(listener: (page: { path: string; command: string }) => void): Unsubscribe;
  /** FS5979: the name of the branch the live App's source checkout is on, or `fork`. */
  forkBranch(): Promise<string>;
  /** U6044a: the colour of the Fork whose data folder the App runs on, or `null` on the live folder. */
  forkColour(): Promise<ForkColour | null>;
  /** FS5979: makes the Fork and opens the branch's App on it; rejects with the failure's text. */
  forkMake(params: { name: string; colour: ForkColour; projects: ForkPick[] }): Promise<void>;
  /** AI7152d, AI7152e: the Forks under `$ROUNDUP_HOME/forks`; `collides` names the other App one collides with. */
  forkList(): Promise<ForkListed[]>;
  /** AI7152e: rewrites that Fork's name and remakes its `.app`; rejects with the refusal's text. */
  forkRename(path: string, name: string): Promise<void>;
  /** AI7152e: rewrites that Fork's colour and remakes its `.app`; rejects with the refusal's text. */
  forkRecolour(path: string, colour: ForkColour): Promise<void>;
  /** FS5979a: the application menu's `Fork for development…`; no payload. */
  onForkSheet(listener: () => void): Unsubscribe;
  /** U7210a: the application menu's `Send feedback…`; no payload. */
  onFeedback(listener: () => void): Unsubscribe;
  onDockReopen(listener: () => void): Unsubscribe;
  /** Opens the app-wide center settings view, on the Updates page when the payload is "updates" (U7208f). */
  onAppSettings(listener: (page: AppSettingsPage | null) => void): Unsubscribe;
  onDaemonExited(listener: (exit: DaemonExited) => void): Unsubscribe;
  /** The calls into that Project's Daemon, with its path filled in. */
  forProject(path: string): AppSeam;
};

/** What a region of an open Project calls: the App's choosers and badge, and its own Project's Daemon. */
export type AppSeam = App & ProjectCalls;

export const INTERNAL_CODE = -32603;

/** Unknown or malformed optional data cannot authorize Event recovery; keep the error identity. */
export const rpcFailureSchema = v.object({
  code: v.number(),
  message: v.string(),
  data: v.fallback(v.optional(v.variant("kind", [
    v.object({ kind: v.literal("events-expired"), oldest: v.pipe(v.number(), v.safeInteger(), v.minValue(1)) }),
    v.object({ kind: v.literal("other-project") }),
    v.object({ kind: v.literal("start-failed"), path: v.string(), id: v.string(), cause: v.string() }),
    v.object({ kind: v.literal("undo-parent"), id: v.string(), name: v.string() }),
    v.object({ kind: v.literal("undo-identity"), id: v.string(), name: v.string() }),
    v.object({ kind: v.literal("undo-pad-name"), name: v.string() }),
  ])), undefined),
});

/** A failed call: the Daemon's own `code` and `message`, or INTERNAL when Tauri, a plugin or a malformed answer failed. */
export class RpcError extends Error {
  readonly code: number;
  readonly data: RpcErrorData | undefined;

  constructor(code: number, message: string, data?: RpcErrorData) {
    super(message);
    this.name = "RpcError";
    this.code = code;
    this.data = data;
  }
}

const refusals = new Set([-32700, -32601, -32602, -32001, -32002, -32003, -32005, -32007, -32009, -32010, -32011]);

/** Only a typed refusal proves a remote mutation failed; all other throws preserve uncertainty. */
// U3791b: this is the foreign-throw ingestion seam; even primitives must retain uncertainty.
// oxlint-disable-next-line anti-slop/no-unknown-parameters
export const outcomeOf = (thrown: unknown): "failed" | "unknown" =>
  thrown instanceof RpcError && refusals.has(thrown.code) ? "failed" : "unknown";


/** U6249b: foreign reads retry 4 times, waiting 250 ms doubling to 4 s, randomised; no caller can change the retry budget.
 * Normalize TypeError because p-retry otherwise retries only network TypeErrors.
 */
export const retryRead = <T>(read: () => Promise<T>): Promise<T> => pRetry(async () => {
  try {
    return await read();
  } catch (thrown) {
    if (thrown instanceof TypeError) throw new Error(thrown.message, { cause: thrown });

    if (thrown instanceof Error) throw thrown;

    throw new RpcError(INTERNAL_CODE, String(thrown));
  }
}, { retries: 4, minTimeout: 250, maxTimeout: 4000, factor: 2, randomize: true });
