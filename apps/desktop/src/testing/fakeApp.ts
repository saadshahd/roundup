import { flush } from "solid-js";
import { projectMenu } from "./menuProbe";
import type { SubscribeParams } from "@contracts/SubscribeParams";
import type { Event as DaemonEvent } from "@contracts/Event";
import type { RpcMethodName, RpcMethods } from "@contracts/methods";
import { isDoor } from "../state/doorNode";
import { OWN_CONTRACT } from "../app/contractMatch";
import * as v from "valibot";
import { RpcError, appSettingsPageSchema } from "../app/seam";
import { menuProbe, probeQuestion, probeRemovalQuestion, questionProbe } from "./menuProbe";
import type { ActionRequest, ActionReply, ProjectCalls, AppSeam, RemovalQuestion, RemovalAnswer, NativeOpen, NativeQuestion, DaemonExit, DaemonExited, FileDrop, MenuItem, OpenTarget, EditorChoice, UpdateFacts, EarlierVersion, UpdateProgress, OutputMessage, PastedImage, Project, StateAlert, MenuBar, MenuBarAction } from "../app/seam";

const CONFLICT = -32003;

const METHOD_NOT_FOUND = -32601;

export type Handlers = {
  [M in RpcMethodName]?: (
    params: RpcMethods[M]["params"],
  ) => RpcMethods[M]["result"] | Promise<RpcMethods[M]["result"]>;
};

/** C7684e: `agent.repeatScan` answers by Agent id: `repeat-hits`, `repeat-partial`, `repeat-failure`, else none. */
function repeatScanFixture(id: string): RpcMethods["agent.repeatScan"]["result"] {
  const hit = { source: { kind: "repeats" as const }, path: "new.ts", start: 3, end: 22, other: { path: "owned.ts", start: 12, end: 31 }, stale: false };

  if (id === "repeat-hits") return { spots: [hit], complete: true };

  if (id === "repeat-partial") return { spots: [hit], complete: false };

  if (id === "repeat-failure") throw new RpcError(-32603, "failed: the scan could not read the Worktree");

  return { spots: [], complete: true };
}

/** C7704b: `agent.spots` answers by Agent id: `spots-tool` (oxlint's on lines 3-5 and an outdated one of tests on lines 7-8 of new.ts), `spots-failure`, else none. */
function spotsFixture(id: string): RpcMethods["agent.spots"]["result"] {
  if (id === "spots-tool") return { spots: [{ source: { kind: "tool", name: "oxlint" }, path: "new.ts", start: 3, end: 5, message: "unused variable", stale: false }, { source: { kind: "tool", name: "tests" }, path: "new.ts", start: 7, end: 8, message: "fails here", stale: true }] };

  if (id === "spots-failure") throw new RpcError(-32603, "failed: the spots could not be read");

  return { spots: [] };
}

/** Reads the regions make once a Project is open answer empty; any other method fails with METHOD_NOT_FOUND until a test installs a handler. */
const emptyReads: Handlers = {
  "daemon.methods": () => OWN_CONTRACT.methods,
  "daemon.ping": () => ({ pong: true, pid: 1, project: "/project", projectKey: "project-0000000000000000", contract: { fingerprint: OWN_CONTRACT.fingerprint } }),
  "rail.tree": () => [],
  "machine.list": () => ({ machines: [], version: "0.1.21" }),
  "machine.sshHosts": () => [],
  "agent.worktreeState": () => ({ ahead: 0, behind: 0, dirty: false }),
  "agent.ownedChanges": () => ({ groups: [] }),
  "agent.remoteMain": () => ({ kind: "none" }),
  "agent.repeatScan": ({ id }) => repeatScanFixture(id),
  "agent.spots": ({ id }) => spotsFixture(id),
  "agent.callPaths": ({ language }) => (language ? { state: "noServer", cause: { kind: "notInstalled", detail: `no language server is known for ${language}` } } : { languages: [] }),
  "agent.skills": () => ({ skills: [] }),
  "agent.links": () => ({ entries: [] }),
  "agent.printedCommands": () => ({ commands: [] }),
  "agent.made": () => [],
  "agent.dir": () => ({ path: "/p" }),
  "agent.linksHeader": () => null,
  "terminal.list": () => [],
  "workstream.queue": () => ({ entries: [] }),
  "project.resources": ({ id }) => ({ id, memory_bytes: -1, cpu_percent: -1, disk_bytes: null }),
  "models.list": () => ({ engines: [{ id: "test-engine", label: "Claude Code", models: [{ id: "test-model", label: "Offered model" }], efforts: [] }] }),
  "engines.status": () => ({ pick: null, wait: null, engines: [], read_at: null, sessions: [] }),
  "terminal.scheme": () => null,
  "todo.list": () => [],
  "search.find": () => ({ hits: [], more: false }),
  "todo.unread": () => [],
  "todo.deletion": () => null,
  "rail.deletion": () => null,
  "todo.listHanded": () => [],
  "message.list": () => [],
  "pad.list": () => [],
  "ask.list": () => [],
  "ask.guess": () => ({ text: null }),
  "deliverable.list": () => [],
  "provenance.history": () => [],
  "message.reconcileWork": ({ id }) => ({ agent: id, actions: [], blocked: [], context: [], pending_checks: [] }),
};

/** One `selectOutput` call: the listener stays here after `release`, so a test can call it late. */
export type FakeOutputSubscription = { id: string; offset: number; listener: (message: OutputMessage) => void; released: boolean; consumed: number[] };

/** One `open_in_editor` call: the path, its `line` and the code editor chosen, when given. */
type EditorCall = { path: string; line?: number; editor?: string };

export type FakeApp = AppSeam & {
  requestAction(request: ActionRequest): Promise<ActionReply>;
  invalidateActions(): void;
  menuBar: MenuBar | null;
  menuBarAction(action: MenuBarAction): void;
  nativeOpen(request: NativeOpen): void;
  questions: NativeQuestion[];
  removalQuestions: RemovalQuestion[];
  answerRemoval: ((answer: RemovalAnswer) => void) | undefined;
  answerQuestion: ((answer: boolean) => void) | undefined;
  questionFailure: Error | null;
  /** Every `rpc` call so far, in call order. */
  calls: { method: RpcMethodName; params: unknown }[];
  handlers: Handlers;
  emit(event: DaemonEvent): void;
  /** Every `subscribe` call so far with the replay it requested, and the `head` the Daemon answers. */
  subscribed: SubscribeParams[];
  head: number;
  /** Every `selectOutput` call so far, in call order. */
  outputSubscriptions: FakeOutputSubscription[];
  /** The next byte position of each Terminal's output stream; `selectOutput` starts there. Set it to start a stream mid-way. */
  outputPositions: Map<string, number>;
  /** What `selectOutput` rejects with while set. */
  outputFailure: RpcError | null;
  /** The Terminal prints `bytes`: they reach its live subscription only, and the stream moves on whether or not anyone listens. Returns the offset they start at. */
  emitBytes(id: string, bytes: Uint8Array): number;
  /** The Terminal prints `text` as UTF-8 bytes. */
  emitOutput(id: string, text: string): number;
  /** The live subscription of `id` was not given `from..to`; the stream resumes at `to`. */
  emitGap(id: string, from: number, to: number): void;
  /** Delivers the native owner's recovery state for `path` (the first Project by default). An omitted `recovery` represents exhausted retries, not the initial unexpected exit. */
  exitDaemon(exit: DaemonExit, path?: string): void;
  /** Every path `close_project` was called for, in order. */
  closed: string[];
  /** Delivers one File drop step to every listener, as the native window would. */
  dropFiles(drop: FileDrop): void;
  /** Every target `open_target` was called with, in order; `openFailure` is what it rejects with. */
  openedTargets: OpenTarget[];
  attemptedTargets: OpenTarget[];
  openFailure: RpcError | null;
  /** Every path `open_in_editor` was called with, in order; `editorFailure` is what it rejects with. */
  editorOpened: string[];
  /** The same calls with their `line`. */
  editorCalls: EditorCall[];
  /** U6372a: what `list_editors` answers, and the code editor each open call carried (`undefined`: none). */
  installedEditors: EditorChoice[];
  openedEditors: (string | undefined)[];
  editorFailure: RpcError | null;
  /** U7208d: what `updates` answers; `emitUpdates` replaces it and tells every `onUpdatesChanged` listener, as a look does. */
  updateFacts: UpdateFacts;
  emitUpdates(facts: UpdateFacts): void;
  /** U7208b, U7208c: while set, `install_update` and `update_core` stay pending until it resolves. `emitUpdateProgress` tells every `onUpdateProgress` listener. */
  updateGate: Promise<void> | null;
  emitUpdateProgress(progress: UpdateProgress): void;
  /** U7208b, U7208c: the `install_update` and `update_core` calls so far, and what each rejects with while set. A core update that succeeds moves the ready version into `core.version`. */
  /** U7208g: the `check_updates` calls so far, what each rejects with while set, and the facts a check sends (`emitUpdates`) when set. Stays pending while `updateGate` is set. */
  updateChecks: number;
  /** U7208h: the `look_for_updates` calls so far, each with its `on`. */
  updateLooks: boolean[];
  updateCheckFailure: RpcError | null;
  updateCheckFacts: UpdateFacts | null;
  earlier: EarlierVersion[];
  earlierReads: number;
  earlierFailure: RpcError | null;
  earlierInstalls: string[];
  earlierInstallFailure: RpcError | null;
  updateInstalls: number;
  updateInstallFailure: RpcError | null;
  coreUpdates: number;
  coreUpdateFailure: RpcError | null;
  /** Every menu `show_context_menu` was called with, in order; `menuChoice` is the id it resolves (`null`: the menu closed with no choice). */
  shownMenus: { items: MenuItem[]; x: number; y: number }[];
  /** `undefined`: the menu stays open until `pickMenu` or `closeMenu`. */
  menuChoice: string | null | undefined;
  menuResolve: ((id: string | null) => void) | null;
  /** Chooses the item labelled `label` (a submenu's child included) of the open menu, and lets the webview run it. */
  pickMenu(label: string): Promise<void>;
  closeMenu(): Promise<void>;
  /** The labels of the last menu shown, top level, with `enabled` when asked. */
  menuLabels(): string[];
  /** Every image `save_pasted_image` was called with, in order; `saveImageFailure` is what it rejects with and `savedImagePath` what it resolves. */
  savedImages: PastedImage[];
  /** Every path `saveDroppedImage` was called with, in order; it rejects with `saveImageFailure` and resolves `savedDroppedPaths` or `/cache/roundup-pasted/<name>`. */
  droppedImages: string[];
  savedDroppedPaths: Map<string, string>;
  clipboardWrites: string[];
  /** Native write edge, kept live through App decorators; tests can replace it after mounting. */
  clipboardWrite(text: string): Promise<void>;
  clipboardFailure: Error | null;
  saveImageFailure: RpcError | null;
  savedImagePath: string;
  /** What the macOS chooser answers; `null` is a cancel. */
  chooser: { path: string | null; savePath: string | null; suggestedNames: string[] };
  /** Recorded window operations; a title handler can reject or hold a write pending. */
  windowOperations: ({ kind: "title"; title: string } | { kind: "drag" } | { kind: "zoom" })[];
  windowTitleHandler: ((title: string) => Promise<void>) | null;
  /** Every Dock badge count set so far, in order. */
  badges: number[];
  /** Every `stateAlert` call in order, and the rejection the next ones fail with. */
  stateAlerts: StateAlert[];
  stateAlertFailure: RpcError | null;
  /** Emits `state-alert-clicked` for the Agent, as a click on its banner does. */
  clickStateAlert(agent: string): void;
  /** The first open Project (setting it makes it the only one open), or the error `open_project` fails with. */
  opened: { project: Project | null; failure: RpcError | null };
  /** Opens another Project beside those open, as `open_project` does, and returns its name and path. */
  add(path: string, name?: string): Project;
  /** The fake Daemon of one open Project: `app` itself for the first, and one with its own calls, handlers, events for any other (S8). */
  of(path: string): FakeApp;
};

const folderOf = (path: string): string => path.split("/").pop() ?? path;

/** U7873a, U7955a: the Daemon refuses a `agent.compareFile` read, and each of `GROUPED`, with no `group` for an Agent with no Worktree; a fake's handler calls this first, so a caller that omits `group` fails its own test. */
const GROUPED = new Set(["agent.callPaths", "agent.repeatScan"]);

export const refuseUngroupedRead = (app: FakeApp, params: { id: string; group?: object }): void => {
  const nodes = app.handlers["rail.tree"]?.(null);

  if (params.group || !Array.isArray(nodes)) return;

  if (nodes.some(node => node.id === params.id && isDoor(node) && node.worktree === null)) throw new RpcError(-32001, `no_worktree: ${params.id}`);
};

export const createFakeApp = (): FakeApp => {
  const menuBarListeners = new Set<(action: MenuBarAction) => void>();
  const nativeListeners = new Set<(request: NativeOpen) => void>();
  let answerAction: Parameters<NonNullable<ProjectCalls["serveActions"]>>[0] | undefined;
  let invalidateActions: (() => void) | undefined;
  let onEvent: ((event: DaemonEvent) => void) | null = null;
  const live = new Map<string, FakeOutputSubscription>();
  const alertClicks = new Set<(agent: string) => void>();
  const exitListeners = new Set<(exit: DaemonExited) => void>();
  const updateListeners = new Set<(facts: UpdateFacts) => void>();
  const progressListeners = new Set<(progress: UpdateProgress) => void>();
  const exited = new Set<string>();
  const dropListeners = new Set<(drop: FileDrop) => void>();
  let open: Project[] = [];
  let primary: string | null = null;
  const others = new Map<string, FakeApp>();

  const nameAt = (path: string): string => open.find((project) => project.path === path)?.name ?? folderOf(path);

  let naming = { automaticRenaming: true, namingGuide: "Use distinguishable meaningful name in title-case; at most 42 characters." };
  let reporting = { automaticReports: false };

  const app: FakeApp = {
    serveActions: async (answer, invalidated) => { invalidateActions?.(); answerAction = answer; invalidateActions = invalidated; },
    requestAction: async request => {
      if (!answerAction) throw new Error("No App answerer is registered");

      return answerAction(request);
    },
    invalidateActions: () => invalidateActions?.(),
    menuBar: null,
    showWindow: async () => {},
    setMenuBar: async menu => { app.menuBar = menu; },
    onMenuBarAction: listener => {
      menuBarListeners.add(listener);

      return () => { menuBarListeners.delete(listener); };
    },
    menuBarAction: action => menuBarListeners.forEach(listener => listener(action)),
    recentProjects: async () => [],
    claudeBinary: async () => ({ path: "/fake/claude", version: "1.0.0" }),
    opencodeBinary: async () => ({ path: "/fake/opencode", version: "1.0.0" }),
    ghStatus: async () => ({ signedIn: true }),
    onNativeOpen: listener => {
      nativeListeners.add(listener);

      return () => { nativeListeners.delete(listener); };
    },
    nativeOpen: request => nativeListeners.forEach(listener => listener(request)),
    calls: [],
    handlers: { ...emptyReads,
      "daemon.getNaming": () => ({ ...naming }),
      "daemon.setNaming": params => {
        if (!params.namingGuide.trim()) throw new RpcError(-32602, "Enter a naming guide before saving.");
        naming = { ...params };

        return null;
      },
      "daemon.getReporting": () => ({ ...reporting }),
      "daemon.setReporting": params => {
        reporting = { ...params };

        return null;
      },
    },
    chooser: { path: null, savePath: null, suggestedNames: [] },
    badges: [],
    stateAlerts: [],
    stateAlertFailure: null,
    clickStateAlert: agent => { for (const listener of alertClicks) listener(agent); },
    windowOperations: [],
    windowTitleHandler: null,
    openedTargets: [],
    attemptedTargets: [],
    openFailure: null,
    editorOpened: [],
    editorCalls: [],
    installedEditors: [],
    openedEditors: [],
    editorFailure: null,
    updateFacts: { roundup: null, core: { version: "0.1.23", ready: null } },
    updateChecks: 0,
    updateLooks: [],
    updateCheckFailure: null,
    updateCheckFacts: null,
    earlier: [],
    earlierReads: 0,
    earlierFailure: null,
    earlierInstalls: [],
    earlierInstallFailure: null,
    updateInstalls: 0,
    updateGate: null,
    emitUpdateProgress: (progress) => { for (const listener of progressListeners) listener(progress); },
    updateInstallFailure: null,
    coreUpdates: 0,
    coreUpdateFailure: null,
    emitUpdates: (facts) => {
      app.updateFacts = facts;

      for (const listener of updateListeners) listener(facts);
    },
    clipboardWrites: [],
    clipboardFailure: null,
    writeClipboardText: (text) => app.clipboardWrite(text),
    clipboardWrite: async (text) => {
      if (app.clipboardFailure) throw app.clipboardFailure;
      app.clipboardWrites.push(text);
    },
    savedImages: [],
    droppedImages: [],
    savedDroppedPaths: new Map<string, string>(),
    shownMenus: [],
    menuChoice: undefined,
    menuResolve: null,
    pickMenu: async (label) => {
      const flat = (items: MenuItem[]): MenuItem[] => items.flatMap((item) => [item, ...flat(item.children ?? [])]);
      const found = flat(app.shownMenus.at(-1)?.items ?? []).find((item) => item.label === label);

      if (!found) throw new Error(`no menu item ${label}`);

      if (!found.children && found.enabled) app.menuResolve?.(found.id);
      await new Promise((done) => setTimeout(done, 0));
    },
    closeMenu: async () => {
      app.menuResolve?.(null);
      await new Promise((done) => setTimeout(done, 0));
    },
    menuLabels: () => (app.shownMenus.at(-1)?.items ?? []).map((item) => item.label),
    saveImageFailure: null,
    savedImagePath: "/Users/me/Library/Caches/roundup-pasted/pasted-1-abcd1234.png",
    opened: {
      get project() {
        return open[0] ?? null;
      },
      set project(project) {
        open = project ? [project] : [];
        primary = null;
        exited.clear();
        others.clear();
      },
      failure: null,
    },
    subscribed: [],
    head: 0,
    // A platform event reaches the page in a task of its own, so it has applied by the time its call returns.
    emit: (event) => {
      if (!onEvent) throw new Error("the webview has not subscribed yet");

      onEvent(event);
      flush();
    },
    outputSubscriptions: [],
    outputPositions: new Map(),
    outputFailure: null,
    emitBytes: (id, bytes) => {
      const offset = app.outputPositions.get(id) ?? 0;

      app.outputPositions.set(id, offset + bytes.length);
      live.get(id)?.listener(bytes);

      return offset;
    },
    emitOutput: (id, text) => app.emitBytes(id, new TextEncoder().encode(text)),
    emitGap: (id, from, to) => {
      app.outputPositions.set(id, to);
      live.get(id)?.listener({ gap: { from, to } });
    },
    closed: [],
    exitDaemon: (exit, path) => {
      const named = path ?? open[0]?.path ?? "";

      if (exit.recovery === "connecting") exited.delete(named);
      else exited.add(named);

      for (const listener of exitListeners) listener({ path: named, ...exit });
      flush();
    },
    dropFiles: (drop) => {
      for (const listener of dropListeners) listener(drop);
      flush();
    },
    canonicalProjectPath: async path => path,
    projects: async () => open.map((project) => ({ ...project, running: !exited.has(project.path) })),
    add: (path, name) => {
      exited.delete(path);

      if (!open.some((project) => project.path === path)) open = [...open, { name: name ?? folderOf(path), path }];

      return { name: nameAt(path), path };
    },
    openProject: async (path) => {
      if (app.opened.failure) throw app.opened.failure;

      return app.add(path);
    },
    closeProject: async (path) => {
      app.closed.push(path);
      open = open.filter((project) => project.path !== path);
      exited.delete(path);
    },
    renameProject: async (path, name, base) => {
      if (!open.some((project) => project.path === path)) throw new RpcError(CONFLICT, `${path} is not open`);

      if (base !== undefined && open.find(project => project.path === path)?.name !== base) throw new RpcError(CONFLICT, "Project name changed");
      const trimmed = name.trim();

      if (name.includes("\n") || name.includes("\r") || Array.from(trimmed).length > 40) throw new RpcError(-32602, "invalid Project name");
      const renamed = { name: trimmed || folderOf(path), path };

      open = open.map((project) => (project.path === path ? renamed : project));

      return renamed;
    },
    of: (path) => {
      primary ??= path;

      if (path === primary) return app;

      const existing = others.get(path);

      if (existing) return existing;

      const other = createFakeApp();
      other.handlers["daemon.getNaming"] = () => app.rpc("daemon.getNaming", null);
      other.handlers["daemon.setNaming"] = params => app.rpc("daemon.setNaming", params);
      other.handlers["daemon.getReporting"] = () => app.rpc("daemon.getReporting", null);
      other.handlers["daemon.setReporting"] = params => app.rpc("daemon.setReporting", params);

      // The Project-wide calls are the one App's; only the Daemon's own calls, events are this Project's.
      Object.assign(other, {
        projects: app.projects,
        canonicalProjectPath: (path: string) => app.canonicalProjectPath(path),
        add: app.add,
        openProject: app.openProject,
        closeProject: app.closeProject,
        renameProject: app.renameProject,
        of: app.of,
        forProject: app.forProject,
        exitDaemon: app.exitDaemon,
        onDaemonExited: app.onDaemonExited,
        onFileDrop: app.onFileDrop,
        chooseProjectPath: app.chooseProjectPath,
        chooseSavePath: app.chooseSavePath,
        ask: app.ask,
        askRemoval: app.askRemoval,
        setDockBadge: app.setDockBadge,
        showWindow: app.showWindow,
        setMenuBar: app.setMenuBar,
        onMenuBarAction: app.onMenuBarAction,
        stateAlert: app.stateAlert,
        onStateAlertClicked: app.onStateAlertClicked,
        setWindowTitle: app.setWindowTitle,
        dragWindow: app.dragWindow,
        zoomWindow: app.zoomWindow,
        windowOperations: app.windowOperations,
        openTarget: app.openTarget,
        openInEditor: app.openInEditor,
        listEditors: app.listEditors,
        savePastedImage: app.savePastedImage,
        saveDroppedImage: app.saveDroppedImage,
        writeClipboardText: (text: string) => app.writeClipboardText(text),
        clipboardWrites: app.clipboardWrites,
        showContextMenu: app.showContextMenu,
      });
      Object.defineProperty(other, "windowTitleHandler", {
        get: () => app.windowTitleHandler,
        set: (handler: FakeApp["windowTitleHandler"]) => { app.windowTitleHandler = handler; },
      });
      others.set(path, other);

      return other;
    },
    forProject: (path) => app.of(path),
    removalQuestions: [],
    answerRemoval: undefined,
    askRemoval: async question => {
      app.removalQuestions.push(question);

      if (app.questionFailure) throw app.questionFailure;
      const answer = probeRemovalQuestion(question);
      app.answerRemoval = chosen => questionProbe.answer?.(chosen);

      return answer;
    },
    questions: [],
    answerQuestion: undefined,
    questionFailure: null,
    ask: async (question) => {
      app.questions.push(question);

      if (app.questionFailure) throw app.questionFailure;
      const answer = probeQuestion(question);
      app.answerQuestion = accepted => questionProbe.answer?.(accepted);

      return answer;
    },
    chooseProjectPath: async () => app.chooser.path,
    chooseSavePath: async (suggestedName) => {
      app.chooser.suggestedNames.push(suggestedName);

      return app.chooser.savePath;
    },
    setDockBadge: async (count) => {
      app.badges.push(count);
    },
    stateAlert: async (alert) => {
      app.stateAlerts.push(alert);

      if (app.stateAlertFailure) throw app.stateAlertFailure;
    },
    onStateAlertClicked: (listener) => {
      alertClicks.add(listener);

      return () => alertClicks.delete(listener);
    },
    setWindowTitle: async (title) => {
      app.windowOperations.push({ kind: "title", title });
      await app.windowTitleHandler?.(title);
    },
    dragWindow: async () => { app.windowOperations.push({ kind: "drag" }); },
    zoomWindow: async () => { app.windowOperations.push({ kind: "zoom" }); },
    rpc: async (method, params) => {
      app.calls.push({ method, params });

      const handler = app.handlers[method];

      if (!handler) throw new RpcError(METHOD_NOT_FOUND, `no handler for ${method}`);

      // SAFETY: every GROUPED method takes an `id` and an optional `group` object.
      const grouped = params as { id: string; group?: object };

      if (GROUPED.has(method)) refuseUngroupedRead(app, grouped);

      return handler(params);
    },
    subscribe: async (listener, params) => {
      onEvent = listener;
      app.subscribed.push(params ?? {});

      return app.head;
    },
    selectOutput: async (id, listener) => {
      if (app.outputFailure) throw app.outputFailure;

      const subscription: FakeOutputSubscription = { id, offset: app.outputPositions.get(id) ?? 0, listener, released: false, consumed: [] };

      app.outputSubscriptions.push(subscription);
      live.set(id, subscription);

      return {
        offset: subscription.offset,
        consumed: (offset) => { subscription.consumed.push(offset); },
        release: async () => {
          subscription.released = true;

          if (live.get(id) === subscription) live.delete(id);
        },
      };
    },
    listEditors: async () => app.installedEditors,
    updates: async () => app.updateFacts,
    checkUpdates: async () => {
      app.updateChecks += 1;
      await app.updateGate;

      if (app.updateCheckFailure) throw app.updateCheckFailure;

      if (app.updateCheckFacts) app.emitUpdates(app.updateCheckFacts);
    },
    lookForUpdates: async (on) => {
      app.updateLooks.push(on);
    },
    installUpdate: async () => {
      app.updateInstalls += 1;
      await app.updateGate;

      if (app.updateInstallFailure) throw app.updateInstallFailure;
    },
    earlierVersions: async () => {
      app.earlierReads += 1;
      await app.updateGate;

      if (app.earlierFailure) throw app.earlierFailure;

      return app.earlier;
    },
    installEarlierVersion: async (version) => {
      app.earlierInstalls.push(version);
      await app.updateGate;

      if (app.earlierInstallFailure) throw app.earlierInstallFailure;
    },
    updateCore: async () => {
      app.coreUpdates += 1;
      await app.updateGate;

      if (app.coreUpdateFailure) throw app.coreUpdateFailure;

      const { core } = app.updateFacts;

      if (core?.ready) app.updateFacts = { ...app.updateFacts, core: { version: core.ready, ready: null } };

      return app.updateFacts;
    },
    onUpdateProgress: (listener) => {
      progressListeners.add(listener);

      return () => progressListeners.delete(listener);
    },
    onUpdatesChanged: (listener) => {
      updateListeners.add(listener);

      return () => updateListeners.delete(listener);
    },
    openTarget: async (target, editor) => {
      app.attemptedTargets.push(target);

      if (app.openFailure) throw app.openFailure;

      app.openedTargets.push(target);
      app.openedEditors.push(editor);
    },
    openInEditor: async (path, line, editor) => {
      if (app.editorFailure) throw app.editorFailure;

      app.editorOpened.push(path);
      const call: EditorCall = { path };

      if (line !== undefined) call.line = line;

      if (editor) call.editor = editor;

      app.editorCalls.push(call);
    },
    showContextMenu: async (items, x, y) => {
      app.shownMenus.push({ items, x, y });
      menuProbe.shown = items;
      menuProbe.count += 1;

      if (app.menuChoice !== undefined) return app.menuChoice;

      return new Promise<string | null>((resolve) => { app.menuResolve = resolve; menuProbe.answer = resolve; });
    },
    savePastedImage: async (image) => {
      if (app.saveImageFailure) throw app.saveImageFailure;

      app.savedImages.push(image);

      return app.savedImagePath;
    },
    saveDroppedImage: async (path) => {
      if (app.saveImageFailure) throw app.saveImageFailure;

      app.droppedImages.push(path);

      return app.savedDroppedPaths.get(path) ?? `/cache/roundup-pasted/${path.split("/").pop()}`;
    },
    onFileDrop: (listener) => {
      dropListeners.add(listener);

      return () => dropListeners.delete(listener);
    },
    selectProjectMenu: async (path, items) => { projectMenu.path = path; projectMenu.items = items ?? []; },
    onProjectPage: (listener) => {
      const receive = (event: Event) => { if (event instanceof CustomEvent) listener(event.detail); };

      window.addEventListener("open-project-page", receive);

      return () => window.removeEventListener("open-project-page", receive);
    },
    forkBranch: async () => "fork",
    forkColour: async () => null,
    forkMake: async () => {},
    forkList: async () => [],
    forkRename: async () => {},
    forkRecolour: async () => {},
    onForkSheet: (listener) => {
      window.addEventListener("open-fork-sheet", listener);

      return () => window.removeEventListener("open-fork-sheet", listener);
    },
    onFeedback: (listener) => {
      window.addEventListener("open-feedback", listener);

      return () => window.removeEventListener("open-feedback", listener);
    },
    onDockReopen: (listener) => {
      window.addEventListener("dock-reopen", listener);

      return () => window.removeEventListener("dock-reopen", listener);
    },
    onAppSettings: (listener) => {
      const receive = (event: Event) => listener(v.parse(appSettingsPageSchema, event instanceof CustomEvent ? event.detail : undefined) ?? null);

      window.addEventListener("open-app-settings", receive);

      return () => window.removeEventListener("open-app-settings", receive);
    },
    onDaemonExited: (listener) => {
      exitListeners.add(listener);

      return () => exitListeners.delete(listener);
    },
  };

  return app;
};
