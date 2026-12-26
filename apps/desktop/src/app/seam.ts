import pRetry from "p-retry";
import * as v from "valibot";
import type { RpcErrorData } from "@contracts/RpcErrorData";
import type { IdleEvidence } from "../perf/idle.ts";
import type { SubscribeParams } from "@contracts/SubscribeParams";
import type { Event as DaemonEvent } from "@contracts/Event";
import type { ForkColour } from "@contracts/data/ForkColour";
import type { RpcMethodName, RpcMethods } from "@contracts/methods";

export const projectSchema = v.object({ name: v.string(), path: v.string() });

export const projectPageSchema = v.object({ path: v.string(), command: v.string() });

export const listedProjectSchema = v.object({ name: v.string(), path: v.string(), running: v.boolean() });

const daemonExitSchema = v.object({
  code: v.nullable(v.number()),
  recovery: v.optional(v.picklist(["waiting", "connecting"])),
  cause: v.optional(v.string()),
  reason: v.optional(v.picklist(["not-responding", "stuck"])),
});

export const daemonExitedSchema = v.object({ path: v.string(), ...daemonExitSchema.entries });

export type ListedProject = v.InferOutput<typeof listedProjectSchema>;

const updateRowSchema = v.object({ version: v.string(), ready: v.nullable(v.string()) });

export const updateFactsSchema = v.object({ roundup: v.nullable(updateRowSchema), core: v.nullable(updateRowSchema) });

export const updateProgressSchema = v.object({ downloaded: v.number(), total: v.nullable(v.number()), stage: v.picklist(["downloading", "installing"]) });

export type UpdateProgress = v.InferOutput<typeof updateProgressSchema>;

export type UpdateFacts = v.InferOutput<typeof updateFactsSchema>;

export const earlierVersionsSchema = v.array(v.object({ version: v.string(), date: v.string(), dataNewer: v.boolean() }));

export type EarlierVersion = v.InferOutput<typeof earlierVersionsSchema>[number];

export const appSettingsPageSchema = v.nullish(v.literal("updates"));

export type AppSettingsPage = NonNullable<v.InferOutput<typeof appSettingsPageSchema>>;

export type DaemonExited = v.InferOutput<typeof daemonExitedSchema>;

export type Project = v.InferOutput<typeof projectSchema>;

export type DaemonExit = v.InferOutput<typeof daemonExitSchema>;

export const nativeOpenSchema = v.variant("kind", [
  v.object({ kind: v.literal("project"), path: v.string() }),
  v.object({ kind: v.literal("link"), url: v.string() }),
]);

export type NativeOpen = v.InferOutput<typeof nativeOpenSchema>;

export type Unsubscribe = () => void;

export type FileDrop = { phase: "over" | "drop" | "leave"; paths: string[]; x: number; y: number };

export type EditorChoice = { id: string; name: string };

export type OpenTarget = { kind: "url"; url: string } | { kind: "path"; path: string; line: number | null };

export type MenuItem = { id: string; label: string; shortcut?: string; group?: string; checked?: boolean; enabled: boolean; children?: MenuItem[] };

export const PASTED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"] as const;

export type PastedImage = { type: (typeof PASTED_IMAGE_TYPES)[number]; bytes: Uint8Array };

export type OutputMessage = Uint8Array | { gap: { from: number; to: number } };

export type OutputSubscription = { offset: number; release(): Promise<void>; consumed(offset: number): void };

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

export type ProjectRequest = Extract<ActionRequest, { method: `project.${string}` }>;

export const isProjectRequest = (request: ActionRequest): request is ProjectRequest => request.method.startsWith("project.");

export type ActionReply = { jsonrpc: "2.0"; id: number; result: object } | { jsonrpc: "2.0"; id: number; error: { code: number; message: string } };

export type ProjectCalls = {
  rpc<M extends RpcMethodName>(
    method: M,
    params: RpcMethods[M]["params"],
  ): Promise<RpcMethods[M]["result"]>;
  subscribe(onEvent: (event: DaemonEvent) => void, params?: SubscribeParams): Promise<number>;
  serveActions?(answer: (request: ActionRequest) => Promise<ActionReply>, invalidated?: () => void): Promise<void>;
  selectOutput(id: string, listener: (message: OutputMessage) => void): Promise<OutputSubscription>;
};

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
  "stop_stuck_daemon",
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
  "path_home",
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
  onState(listener: (snapshot: CaptureState) => void, registered?: () => void): Unsubscribe;
};

export type RemovalAnswer = "this" | "all" | "cancel";

export type RemovalQuestion = { title: string; message: string; thisLabel: string; allLabel: string; cancelLabel: string };

export type NativeQuestion = { title: string; message: string; okLabel: string; cancelLabel: string; suppressible?: string };

export type NativeAnswer = boolean | { accepted: boolean; suppressed: boolean };

const nativeAnswerSchema = v.union([
  v.pipe(v.boolean(), v.transform(accepted => ({ accepted, suppressed: false }))),
  v.object({ accepted: v.boolean(), suppressed: v.boolean() }),
]);

export const answerOf = (answer: NativeAnswer): { accepted: boolean; suppressed: boolean } => v.parse(nativeAnswerSchema, answer);

export const claudeBinarySchema = v.object({ path: v.string(), version: v.nullable(v.string()) });

export const ghStatusSchema = v.object({ signedIn: v.nullable(v.boolean()) });

export const opencodeBinarySchema = v.object({ path: v.string(), version: v.nullable(v.string()) });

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

export type ForkPick = { key: string; agents: "all" | "none" | string[] };

export type StateAlert = { agent: string; title: string; body: string; alert: boolean; sound: boolean };

export const feedbackFactsSchema = v.object({ version: v.string(), commit: v.string(), macos: v.string() });

export type FeedbackFacts = v.InferOutput<typeof feedbackFactsSchema>;

export const stateAlertClickedSchema = v.object({ agent: v.string() });

export type ForkListed = { path: string; name: string; colour: ForkColour; collides: string | null };

export type App = {
  recentProjects(): Promise<string[]>;
  claudeBinary(): Promise<v.InferOutput<typeof claudeBinarySchema> | null>;
  opencodeBinary(): Promise<v.InferOutput<typeof opencodeBinarySchema> | null>;
  ghStatus(): Promise<v.InferOutput<typeof ghStatusSchema> | null>;
  onFactsChanged(listener: () => void): Unsubscribe;
  capture?: CapturePort | undefined;
  onNativeOpen?: ((listener: (request: NativeOpen) => void, fail?: (cause: string) => void) => Unsubscribe) | undefined;
  recordIdleEvidence?: ((record: IdleEvidence) => Promise<void>) | undefined;
  writeClipboardText(text: string): Promise<void>;
  ask(question: NativeQuestion): Promise<NativeAnswer>;
  askRemoval(question: RemovalQuestion): Promise<RemovalAnswer>;
  projects(): Promise<ListedProject[]>;
  openProject(path: string): Promise<Project>;
  linkRead?(path: string, url: string): Promise<object>;
  canonicalProjectPath(path: string): Promise<string>;
  closeProject(path: string): Promise<void>;
  stopStuckDaemon(path: string): Promise<void>;
  renameProject(path: string, name: string, base?: string): Promise<Project>;
  chooseProjectPath(): Promise<string | null>;
  chooseSavePath(suggestedName: string): Promise<string | null>;
  setDockBadge(count: number): Promise<void>;
  setMenuBar(menu: MenuBar): Promise<void>;
  showWindow(): Promise<void>;
  onMenuBarAction(listener: (action: MenuBarAction) => void): Unsubscribe;
  stateAlert(alert: StateAlert): Promise<void>;
  onStateAlertClicked(listener: (agent: string) => void): Unsubscribe;
  setWindowTitle(title: string): Promise<void>;
  dragWindow(): Promise<void>;
  zoomWindow(): Promise<void>;
  feedbackFacts?(): Promise<FeedbackFacts>;
  openTarget(target: OpenTarget, editor?: string): Promise<void>;
  pathHome(homes: string[]): Promise<string | null>;
  openInEditor(path: string, line?: number, editor?: string): Promise<void>;
  listEditors(): Promise<EditorChoice[]>;
  updates(): Promise<UpdateFacts>;
  checkUpdates(): Promise<void>;
  lookForUpdates(on: boolean): Promise<void>;
  installUpdate(): Promise<void>;
  earlierVersions(): Promise<EarlierVersion[]>;
  installEarlierVersion(version: string): Promise<void>;
  updateCore(): Promise<UpdateFacts>;
  onUpdateProgress(listener: (progress: UpdateProgress) => void): Unsubscribe;
  onUpdatesChanged(listener: (facts: UpdateFacts) => void): Unsubscribe;
  savePastedImage(image: PastedImage): Promise<string>;
  saveDroppedImage(path: string): Promise<string>;
  showContextMenu(items: MenuItem[], x: number, y: number): Promise<string | null>;
  onFileDrop(listener: (drop: FileDrop) => void): Unsubscribe;
  selectProjectMenu(path: string | null, items?: MenuItem[]): Promise<void>;
  onProjectPage(listener: (page: { path: string; command: string }) => void): Unsubscribe;
  forkBranch(): Promise<string>;
  forkColour(): Promise<ForkColour | null>;
  forkMake(params: { name: string; colour: ForkColour; projects: ForkPick[] }): Promise<void>;
  forkList(): Promise<ForkListed[]>;
  forkRename(path: string, name: string): Promise<void>;
  forkRecolour(path: string, colour: ForkColour): Promise<void>;
  onForkSheet(listener: () => void): Unsubscribe;
  onFeedback(listener: () => void): Unsubscribe;
  onDockReopen(listener: () => void): Unsubscribe;
  onAppSettings(listener: (page: AppSettingsPage | null) => void): Unsubscribe;
  onDaemonExited(listener: (exit: DaemonExited) => void): Unsubscribe;
  forProject(path: string): AppSeam;
};

export type AppSeam = App & ProjectCalls;

export const NOT_FOUND_CODE = -32001;

export const CONFLICT_CODE = -32003;

export const INTERNAL_CODE = -32603;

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

export const DAEMON_STUCK = -32013;

const refusals = new Set([-32700, -32601, -32602, -32001, -32002, -32003, -32005, -32007, -32009, -32010, -32011, -32012, DAEMON_STUCK]);

// oxlint-disable-next-line anti-slop/no-unknown-parameters
export const outcomeOf = (thrown: unknown): "failed" | "unknown" =>
  thrown instanceof RpcError && refusals.has(thrown.code) ? "failed" : "unknown";


export const retryRead = <T>(read: () => Promise<T>): Promise<T> => pRetry(async () => {
  try {
    return await read();
  } catch (thrown) {
    if (thrown instanceof TypeError) throw new Error(thrown.message, { cause: thrown });

    if (thrown instanceof Error) throw thrown;

    throw new RpcError(INTERNAL_CODE, String(thrown));
  }
}, { retries: 4, minTimeout: 250, maxTimeout: 4000, factor: 2, randomize: true });
