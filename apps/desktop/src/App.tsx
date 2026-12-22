import pRetry from "p-retry";
import { createProjectOpening, ProjectOpening } from "./window/ProjectOpening";
import { isTextEntry } from "./keys/focus";
import { focusPane } from "./bubbles/focus";
import { LinksHeader } from "./links/LinksHeader";
import { ResumeBar } from "./continuation/ResumeBar";
import { createProjectPanes } from "./terminal/ProjectPanes";
import { InProject } from "./window/InProject";
import { ProjectCentre } from "./window/ProjectCentre";
import { ReducedMotionContext } from "./app/reducedMotion";
import { pressFeedback } from "./ui/pressFeedback";
import { inputSource } from "./ui/inputSource";
import { copy, storageCopy } from "./app/copy";
import { storageProblems } from "./state/storage";
import "./state/storage.css";
import { textTarget } from "./ui/contextMenu";
import { AppSettings } from "./settings/AppSettings";
import { createSettingsView } from "./state/settingsView";
import { appSettings, applyAppAppearance } from "./settings/preferences";
import { captureActions, registerKeys } from "./keys/registry";
import { CHORDS, LEADER, chordsOf } from "./keys/chords";
import { dayCall } from "./header/dayCall";
import { BusyButton } from "./ui/BusyButton";
import "./buttons.css";
import "./window/RestoreHost.css";
import { lazyOnIdle, whenIdle } from "./app/idleChunks";
import { PadHost } from "./pads/PadDrawer";
import { lazy, createEffect, createMemo, createRoot, createSignal, createUniqueId, For, getOwner, isDisposed, Loading, onCleanup, onSettled, runWithOwner, Show, untrack, type Accessor } from "solid-js";
import { ChooseProject, EmptyShelf } from "./window/FirstRun";
import { EmptyRail } from "./rail/EmptyRail";
import { Layout } from "./window/Layout";
import { createWindowFocus } from "./window/focus";
import { createMenuWriter, projectMenuItems, undoAction, watchMenuBar } from "./window/menuBar";
import { makeEventListener } from "@solid-primitives/event-listener";
import { Tabs } from "./ui/Tabs";
import { Reopen } from "./window/Reopen";
import { createDropTargets } from "./window/dropTargets";
import type { Requested } from "@contracts/project/Requested";
import type { OpenRequest } from "./window/nativeOpen";
import type { App as AppCalls, DaemonExit } from "./app/seam";
import { DrawerHost } from "./drawer/DrawerHost";
import { PadCentre } from "./pads/PadCentre";
import { BoardCentre } from "./boards/BoardCentre";
import { InboxKey } from "./inbox/Inbox";
import { WindowBar } from "./header/WindowBar";
import { NextSlot } from "./header/NextSlot";
import { Strip } from "./header/Strip";
import type { StripTab } from "./header/tab";
import { dismissable } from "./ink/recovery";
import { FloatingLine } from "./ink/FloatingLine";
import { exitText } from "./ink/exitText";
import { attentionCounts, attentionHolders, queueEntries } from "./rail/attention";
import { createNextAction } from "./rail/nextAction";
import { causesOf } from "./header/tab";
import { nameOf, revealTerminal } from "./bubbles/places";
import { createDockBadge } from "./rail/DockBadge";
import { createProjectAlerts } from "./state/projectAlerts";
import { createStateAlerts } from "./rail/stateAlerts";
import { createBusy } from "./state/busy";
import { createWriting, WritingContext } from "./state/writing";
import { Rail } from "./rail/Rail";
import { createRailPeek } from "./rail/peek";
import { createRailSlide, createChangesFold } from "./rail/slide";
import { Help } from "./keys/Help";
import { createLeader } from "./keys/Leader";
import type { LinkContent } from "@contracts/link/LinkContent";
import { Capture } from "./todos/Capture";
import { createNow, DisplayClockContext } from "./state/clock";
import type { Clock } from "./state/clock";
import { createProjectRenames } from "./state/projectRenames";
import { createProjectsState, type OpenTab } from "./state/projects";
import { createProjectDrafts, ProjectDraftsContext } from "./state/connectedProject";
import type { ConnectedProject } from "./state/connectedProject";
import { connectedEntries, connectedOf, createConnections, failedOf } from "./state/connections";
import { lazyXtermEmulators } from "./terminal/lazyEmulator";
import type { EmulatorFactory } from "./terminal/emulator";
import { webChime } from "./toasts/chime";
import type { Chime } from "./toasts/chime";
import { AskBar } from "./ask/AskBar";
import { Feedback } from "./feedback/Feedback";
import { createToastQueue } from "./toasts/queue";
import { createMessageToast, createMessageToasts, ToastQueueContext } from "./ink/messageToast";
import { Toasts } from "./toasts/Toasts";
import type { Guest } from "./share/GuestShare";
import { plainFailure } from "./app/refusalCopy";
import { SharingContext, sharingOf } from "./share/sharing";
import { deletionToasts } from "./toasts/deletions";
import { UpdatesHost } from "./toasts/UpdatesHost";
import { watchProject } from "./toasts/watch";
import { Switcher } from "./switcher/Switcher";
import { ProjectPicker } from "./switcher/ProjectPicker";
import type { ShelfRequest } from "./state/projectView";
import { createShelfFrame } from "./shelf/frame";
import { Shelf, createShelfTabs, ShelfTabs, ProjectShelfTabs } from "./shelf/Shelf";
import { shelfKeys } from "./shelf/keys";
import { createEdgePeek } from "./ui/edgePeek";
import { createWidths } from "./resize/widths";
import { RailStrip } from "./rail/RailStrip";
import { isDoor } from "./state/doorNode";
import { logFailure } from "./app/log";

const ForkSheet = lazy(() => import("./fork/ForkSheet").then(module => ({ default: module.ForkSheet })));

const TodoHost = lazyOnIdle("todo.host", () => import("./todos/TodoDrawer").then(module => module.TodoHost));

const WalkHost = lazy(() => import("./pads/WalkHost").then(module => ({ default: module.WalkHost })));

const GuestShare = lazy(() => import("./share/GuestShare").then(module => ({ default: module.GuestShare })));

const RestoreHost = lazy(() => import("./window/RestoreHost").then(module => ({ default: module.RestoreHost })));


const revealCause = (rail: ConnectedProject["rail"], path: string, id: string) => {
  const terminal = rail.terminals().find(each => each.id === id);

  if (terminal) queueMicrotask(() => revealTerminal(rail, path, terminal));
};

const daemonExitText = ({ code, recovery, cause, reason }: DaemonExit): string | null =>
  reason ? copy.daemonNotResponding : recovery ? null : cause ?? copy.daemonExit(exitText(code === null ? { kind: "signal" } : { kind: "code", code }));

const stripTabOf = (tab: OpenTab, rail: ConnectedProject["rail"] | undefined, base: StripTab["base"], busy: boolean): StripTab => {
  const nodes = rail?.nodes ?? [];
  const terminals = rail?.terminals() ?? [];

  return {
    path: tab.project.path,
    name: tab.project.name,
    base,
    exitText: tab.exit ? daemonExitText(tab.exit) : null,
    causes: causesOf(tab.exit ? tab.notRunning ? "notRunning" : "exited" : null, queueEntries([{ path: tab.project.path, name: tab.project.name, nodes, terminals, dismissed: rail?.dismissed }]), nameOf),
    busy,
    ...attentionCounts(attentionHolders(nodes, terminals, rail?.dismissed)),
    live: nodes.filter(node => node.kind === "agent" && rail?.exitOf(node) === null).length,
    exited: nodes.filter(node => node.kind === "agent" && rail?.exitOf(node) !== null).length,
    running: nodes.flatMap((node) => (isDoor(node) && node.status && RUNNING.has(node.status.kind) ? [node.name] : [])),
  };
};

const linkedItem = (content: LinkContent, onLateFailure: (message: string) => void) =>
  content.kind === "pad" ? <PadHost name={content.id} heading={content.section?.heading} onLateFailure={onLateFailure} />
    : content.kind === "todo" ? <TodoHost id={content.todo.id} />
      : content.kind === "restore" ? <RestoreHost content={content} /> : null;

const linkedWalk = (content: Extract<LinkContent, { kind: "pad" }>, path: string, finish: () => void) => <WalkHost name={content.id} text={content.pad.text} path={path} finish={finish} />;

const RUNNING = new Set(["working", "needs-you", "blocked"]);

// The fold helper loads after mount so Motion's layout projection stays out of the entry bundle (R3800).
const documentMotion = (reducedMotion: Accessor<boolean>) => {
  const fold = new Promise<void>(whenIdle).then(() => import("./ui/fold")).then(({ foldMotion }) => foldMotion(document, reducedMotion));

  return () => void fold.then(stop => stop());
};

const documentInput = () => {
  pressFeedback(document);
  inputSource(document);
};

export const App = (props: {
  app: AppCalls;
  reducedMotion: Accessor<boolean>;
  clock: Clock;
  createEmulator?: EmulatorFactory | undefined;
  prepareIdle?: ((project: ConnectedProject) => void) | undefined;
  initialShelfOpen?: boolean;
  observeTerminal?: ((project: string | null, id: string | null) => void) | undefined;
  /** U410: the Toast sound; the webview's own by default. */
  chime?: Chime | undefined;
  /** App-run draft authority; embedding callers may supply the same holder to surface owners. */
  drafts?: ReturnType<typeof createProjectDrafts>;
  guest?: Guest | undefined;
}) => {
  const clearBrowserSelection = (event: MouseEvent) => {

    if (event.button !== 0 || event.ctrlKey) return;

    // Crepe owns its selection while a formatting control runs.
    if (event.target instanceof Element && event.target.closest(".pad-rich-editor")) return;

    window.getSelection()?.removeAllRanges();
    const editing = document.activeElement;

    if ((editing instanceof HTMLInputElement || editing instanceof HTMLTextAreaElement)
      && editing !== event.target && editing.selectionStart !== null) {
      editing.setSelectionRange(editing.selectionEnd, editing.selectionEnd);
    }
  };

  const suppressBrowserMenu = (event: MouseEvent) => {
    if (!textTarget(event.target)) event.preventDefault();
  };

  documentInput();
  onSettled(() => documentMotion(props.reducedMotion));
  makeEventListener(window, "contextmenu", suppressBrowserMenu);
  makeEventListener(window, "pointerdown", clearBrowserSelection, true);

  applyAppAppearance();
  const projects = createProjectsState(props.app);
  const settingsView = createSettingsView();
  const settingsOpen = settingsView.open;
  const drafts = props.drafts ?? createProjectDrafts();
  registerKeys({ kind: "app" }, ["⌘Z", "⇧⌘Z"].map(keys => ({
    action: CHORDS[keys === "⌘Z" ? "edit.undo" : "edit.redo"],
    when: () => !isTextEntry(document.activeElement),
    capture: focus => {
      const path = projects.active();
      const undo = undoAction(path ? drafts(path).undo : null, keys === "⇧⌘Z", focus);

      return {
        available: () => path !== null && projects.active() === path && undo.available && !isTextEntry(focus),
        label: undo.label,
        invoke: undo.run,
      };
    },
  })));
  const tabsId = createUniqueId();
  const { focus, setFocus, menuFocus, visible } = createWindowFocus();

  // U413: roundup is in front while its window has focus and is visible.
  const inFront = () => document.hasFocus() && document.visibilityState === "visible";
  const toasts = createToastQueue(inFront, untrack(() => props.chime) ?? webChime(), Date.now, createBusy()), writing = createWriting(inFront);
  /** U6249d: a failure of OS integration (Dock badge, State alert, menu bar) is not the user's to act on; the log holds its cause and the screen shows nothing. */
  const hide = (cause: string) => logFailure(copy.osIntegrationLog, cause);
  const alerts = createStateAlerts(alert => props.app.stateAlert(alert), inFront, cause => { if (cause !== null) hide(cause); });
  const projectAlerts = createProjectAlerts();
  // U348: a drag of files over the window; the Projects' regions hear the drops it lets through.
  const dropTargets = createDropTargets(props.app, { rail: () => railOf(projects.active() ?? ""), select: projects.select });
  onCleanup(dropTargets.start());

  const keys = createMemo(() => projects.tabs().map((tab) => tab.project.path));

  const connections = createConnections(keys, {
    app: dropTargets.app, tabOf: path => projects.tabs().find(tab => tab.project.path === path), reducedMotion: () => props.reducedMotion(),
    now: () => pollingNow(), clock: () => props.clock(), drafts, onRecovered: projects.connected,
    onRequested: request => answer(request), onOpen: (request, signal) => opening.answer(request, signal),
    configFailure: (path, file, cause) => { const item = `config:${file}:${cause}`; toasts.push({ key: item, item, kind: "error", name: file, line: cause, selected: false, open: () => null, project: path }); },
    watch: open => watchProject(open, toasts.push, () => projects.select(open.project.path), () => projects.active() === open.project.path, toasts.settle, alerts, toasts.suppress, () => projectAlerts.level(open.project.path), writing, toasts.withdraw),
    active: path => projects.active() === path,
    viewing: path => projects.active() === path && visible() && focus() === "focused" && !settingsOpen(),
    open: () => projects.tabs().map(tab => tab.project), nodes: path => railOf(path)?.nodes ?? [],
    openIn: (path, workstream) => { railOf(path)?.select(workstream, "open"); projects.select(path); },
    openShelf: tab => openShelf(tab),
  });

  const connectionOf = (path: string): ConnectedProject | undefined => connectedOf(connections().get(path));

  const railOf = (path: string): ConnectedProject["rail"] | undefined => connectionOf(path)?.rail;

  const isWorking = () => projects.tabs().some((tab) => {
    const connection = connectedOf(connections().get(tab.project.path));

    return !tab.exit && connection
      && connection.rail.nodes.some((node) => isDoor(node) && node.status?.kind === "working");
  });

  const now = createNow(props.clock, isWorking, visible);
  // Display demand must not enable the Worktree RPC cadence.
  const pollingNow = createMemo<number>((previous) => visible() && isWorking() ? now() : previous ?? untrack(now));
  const [jumpFailure, setJumpFailure] = createSignal<string | null>(null);
  const [windowFailure, setWindowFailure] = createSignal<string | null>(null);
  // U5541: a failed publication read keeps its line; the menu bar's own refusals go to the log.
  const [menuBarFailure, setMenuBarFailure] = createSignal<string | null>(null);
  const railFailure = () => windowFailure() ?? (activeTab()?.exit ? activeTab()?.reopenFailure ?? daemonExitText(activeTab()!.exit!) : null) ?? (projects.tabs().length > 0 ? projects.failure() : null) ?? menuBarFailure();
  const railLine = dismissable(railFailure);
  const storageLine = dismissable(() => storageFailures().length > 0 ? storageCopy.failure(storageFailures()) : null);
  const capture = props.app.capture;
  onSettled(() => {
    // U6249d: C1 retries twice, at 0.5 s and 2 s, then goes to the log.
    if (capture) void pRetry(() => capture.configure(appSettings().quickAddAnywhere || null), { retries: 2, minTimeout: 500, factor: 4 }).catch(error => hide(String(error)));
  });
  onCleanup(() => { void capture?.configure(null); });

  createEffect(projects.active, () => { setJumpFailure(null); }, { defer: true });

  const { renaming: renamingProjects, rename: renameProject } = createProjectRenames(projects);

  const opening = createProjectOpening(projects, path => props.app.forProject(path));
  const answer = (request: Requested) => void renameProject(request.path, request.name);

  const tabOf = (path: string) => () => projects.tabs().find((tab) => tab.project.path === path);

  const [nativeFailure, setNativeFailure] = createSignal<{ message: string; action?: { label: string; run: () => void } } | null>(null);
  const failNative = (message: string | null, action?: { label: string; run: () => void }) => setNativeFailure(message === null ? null : action ? { message, action } : { message });
  let nativeHandler: Promise<(request: OpenRequest) => void> | undefined;
  const routeNativeOpen = (request: OpenRequest) => void nativeHandler?.then(handle => handle(request)).catch(error => failNative(String(error)));
  const owner = getOwner();
  // The module can load after the App has gone; a gone App watches nothing.
  onSettled(() => {
    const app = props.app;

    nativeHandler = import("./window/nativeOpen").then(({ watchNativeOpen }) => owner && isDisposed(owner) ? () => {} : runWithOwner(owner, () => watchNativeOpen({ solid: { createEffect, createSignal, onCleanup, untrack }, app, projects, connectionOf, item: linkedItem, walk: linkedWalk, fail: failNative, openShelf: tab => { settingsView.close(false); openShelf(tab); } }))!);

    return app.onNativeOpen?.(routeNativeOpen, cause => failNative(cause));
  });

  const next = createNextAction({ app: untrack(() => props.app), projects, connectionOf, leaveSettings: () => settingsView.close(false) });

  untrack(() => watchMenuBar({
    solid: { createEffect, createMemo, createSignal, onCleanup }, app: props.app, tabs: projects.tabs,
    connection: connectionOf, open: () => setFocus("menu"),
    select: (path, agent) => {
      next.arrive(path, agent);
      setFocus(document.hasFocus() ? "focused" : "blurred");
    },
    fail: setMenuBarFailure, hide,
  }));

  const stripTabs = createMemo<StripTab[]>(() =>
    projects.tabs().map((tab) => stripTabOf(tab, railOf(tab.project.path), projects.base(tab.project.path), connections().get(tab.project.path)?.kind === "connecting")),
  );

  const activeTab = createMemo(() => projects.tabs().find((tab) => tab.project.path === projects.active()));

  const activeConnection = createMemo(() => connectionOf(projects.active() ?? ""));
  const activeFailure = createMemo(() => failedOf(connections().get(projects.active() ?? "")));
  const activeBusy = () => projects.tabs().length > 0 && activeConnection() === undefined && activeFailure() === undefined;
  const [captureConnection, setCaptureConnection] = createSignal<ConnectedProject | undefined>(undefined, { ownedWrite: true });
  const captureOwner = () => captureConnection() ?? activeConnection();

  const [captureOpen, setCaptureOpen] = createSignal(false, { ownedWrite: true });
  const [captureChoosing, setCaptureChoosing] = createSignal(false);

  const openCapture = async () => {
    if (captureChoosing()) return;

    if (projects.active() === null) {
      setCaptureChoosing(true);
      await projects.choose();
      setCaptureChoosing(false);

      if (projects.active() === null) return;
    }

    setCaptureOpen(true);
  };

  registerKeys({ kind: "app" }, [{ action: CHORDS["tab.reopen"], capture: () => ({ available: () => true, invoke: () => void projects.reopenClosed() }) }]);

  // The quick-add press is a setting: the registration follows it.
  createEffect(() => chordsOf(CHORDS["todo.capture"]), chords => runWithOwner(owner, () => createRoot(dispose => {
    registerKeys({ kind: "app" }, [{
      action: CHORDS["todo.capture"],
      chords,
      capture: () => ({
        available: () => !captureChoosing() && (projects.active() === null || connectionOf(projects.active()!)?.daemonExit() === null),
        invoke: () => void openCapture(),
      }),
    }]);

    return dispose;
  })));

  const storageFailures = createMemo(() => {
    const open = activeConnection();
    const railKey = open ? `roundup:rail:${open.project.path}` : null;

    return storageProblems().filter(problem => problem.key !== railKey);
  });

  createEffect(() => props.prepareIdle && activeConnection(), open => { if (open) untrack(() => props.prepareIdle?.(open)); });

  // U370, U373, U4457: the Shelf's open state and open tab, kept per Project.
  const shelfElement = () => document.querySelector<HTMLElement>(".shelf");
  const frame = createShelfFrame(projects.active, props.reducedMotion, () => void shelfElement()?.offsetWidth, props.initialShelfOpen ?? false);

  const openShelf: ShelfRequest = (tab) => {
    frame.setTab(tab);

    if (!frame.open()) frame.toggle("key");
  };

  const widths = createWidths(projects.active);

  // U6228: the Rail folds to a strip of Workstream marks; focus follows the control the user pressed, and `⌘K R` toggles it.
  const railSlide = createRailSlide(widths, () => props.reducedMotion());

  registerKeys({ kind: "leader" }, [{ action: LEADER["leader.rail"], capture: () => ({
    available: () => activeConnection() != null, invoke: () => railSlide.set(!widths.collapsed(), "key"),
  }) }]);
  createChangesFold(() => activeConnection()?.hasView("changes") === true, widths, railSlide, frame, () => activeConnection()?.viewSource() ?? "pointer", projects.active);
  const railToggle = () => projects.tabs().length > 0 ? { collapsed: widths.collapsed(), onToggle: () => railSlide.set(!widths.collapsed(), "click") } : undefined;
  const railPeeking = createRailPeek(widths.collapsed, () => document.querySelector(".rail"));
  const shelfTabs = createShelfTabs(frame);
  const shelfFocus = shelfKeys({ frame, shelf: shelfElement, connection: activeConnection });
  // U6224: the bar tabs promote through their own click; counting their press as use would let that click close what it just opened.
  createEdgePeek({ edge: "trailing", region: shelfElement, state: frame, promote: (target) => { if (!target.closest(".shelf-tabs")) frame.promote(); } });

  const views = [
    ["resources", copy.resources],
    ["made", copy.deliverables], ["notes", copy.recoverNotes],
  ] as const;

  const nativeMenu = createMemo(() => {
    menuFocus();
    const connected = activeConnection();
    const path = projects.active();

    return { path, items: projectMenuItems(menuFocus(), connected !== undefined, path ? drafts(path).undo : null) };
  });

  const writeMenu = untrack(() => createMenuWriter(props.app, setWindowFailure));

  createEffect(nativeMenu, () => { void writeMenu(() => untrack(nativeMenu)); });
  onCleanup(untrack(() => props.app.onProjectPage(({ path, command }) => {
    if (path !== projects.active()) return;
    const open = connectionOf(path);

    if (!open) return;

    if (command.startsWith("view:")) {
      const view = command.slice(5);

      if (views.some(([id]) => id === view) && (view !== "resources" || open.rail.nodes.some(node => node.id === open.rail.selected() && (node.kind === "agent" || node.kind === "workstream" && node.attempt !== null)))) { if (open.hasView(view)) open.hideView(view); else open.showView(view); }
    } else captureActions(menuFocus()).find(action => action.value === command && action.available())?.run();
  })));

  // FS5979a: one sheet, and only with a Project open; a second request while it is open changes nothing.
  const [forkOpen, setForkOpen] = createSignal(false);
  const [forkAsked, setForkAsked] = createSignal(false);
  onCleanup(untrack(() => props.app.onForkSheet(() => { if (projects.tabs().length > 0) { setForkAsked(true); setForkOpen(true); } })));
  const forkSources = () => projects.tabs().map(tab => ({ path: tab.project.path, name: tab.project.name, nodes: railOf(tab.project.path)?.nodes ?? [] }));

  /** U181, U180: that Project opens and the first cause of its mark is reached by its own route: an Agent's row selected, a Terminal's Bubble, an exit's `Reopen`. */
  const jumpTo = (path: string) => {
    const rail = railOf(path);
    const first = stripTabs().find(tab => tab.path === path)?.causes[0];

    if (first?.kind === "agent") next.arrive(path, first.id);
    else projects.select(path);

    if (rail && first?.kind === "terminal") revealCause(rail, path, first.id);
  };

  // U5232e: a click on a State alert opens that Agent in its Project, as a click on its Rail row does.
  onCleanup(untrack(() => props.app.onStateAlertClicked(agent => {
    const path = [...connections().keys()].find(each => railOf(each)?.nodes.some(node => node.id === agent));

    if (path === undefined) return setNativeFailure({ message: copy.alertAgentGone });

    railOf(path)?.select(agent, "open");
    projects.select(path);
  })));

  onCleanup(shelfFocus.stop);

  createDockBadge({ app: untrack(() => props.app), rails: () => connectedEntries(connections()).map(([path, connection]) => ({ alerts: projectAlerts.level(path), nodes: attentionHolders(connection.rail.nodes, connection.rail.terminals(), connection.rail.dismissed) })), onFailure: hide });

  const panes = createProjectPanes({
    toasts, active: projects.active, connectionOf, createEmulator: (path) => props.createEmulator ?? lazyXtermEmulators(path), observeTerminal: (path, id) => props.observeTerminal?.(path, id),
    arrival: projects.arrival, focusPane, notice: jumpFailure, openObject: (url, surface) => routeNativeOpen({ kind: "link", url, surface }), over: active => <ResumeBar notify={toasts.notify} active={active} projects={() => connectedEntries(connections()).map(([, connection]) => connection)} />, header: active => <LinksHeader active={active} />,
  });

  // U7314g: the window's failures show in the Toast queue this component provides, so the queue is passed, not read from context.
  createMessageToast({ started: true, get message() { return railLine.message(); }, dismiss: railLine.dismiss, get recover() { return projects.readFailure() && projects.tabs().length > 0 && !windowFailure() && !activeTab()?.exit ? { run: () => projects.reload() } : undefined; },
    get action() { return <Show when={activeTab()?.exit && !activeTab()?.exit?.recovery}><Reopen onReopen={() => void projects.reopen(activeTab()!.project.path)} busy={projects.reopening()} stuck={activeTab()?.exit?.reason === "stuck"} /></Show>; } }, toasts);

  createMessageToasts(keys, path => {
    const failure = () => connectionOf(path)?.rail.commandFailure;
    const name = () => tabOf(path)()?.project.name ?? "";
    const text = () => projects.active() !== path && failure()?.surface() === "rail" ? failure()?.message() : null;

    return { started: true, get message() { return text() && `${name()}: ${text()}`; }, dismiss: () => failure()?.clear(), action: <button data-button="quiet" type="button" onClick={() => projects.select(path)}>{copy.openDraft} {name()}</button> };
  }, toasts);

  createMessageToast({ started: true, get message() { return nativeFailure()?.message; }, dismiss: () => setNativeFailure(null), get recover() { return nativeFailure()?.action; } }, toasts);
  createMessageToast({ started: true, get message() { return storageLine.message(); }, dismiss: storageLine.dismiss, recover: { run: () => Promise.all(storageFailures().map(problem => problem.retry())), label: storageCopy.saveRetry } }, toasts);

  const sharing = untrack(() => sharingOf(props.guest, props.app, activeConnection, error => setNativeFailure({ message: plainFailure(error) })));

  return (
    <ReducedMotionContext value={props.reducedMotion}><SharingContext value={sharing}><DisplayClockContext value={now.subscribe}><ProjectDraftsContext value={drafts}><ToastQueueContext value={toasts}><WritingContext value={writing}><Show when={projects.loaded()}>
      <ProjectOpening opening={opening} />
      <Tabs.Root id={tabsId} value={projects.active()} onValueChange={({ value }) => projects.select(value)} activationMode="manual" style={{ display: "contents" }}
        ids={{
          trigger: (path) => `tabs:${tabsId}:trigger-${encodeURIComponent(path)}`,
          content: (path) => `tabs:${tabsId}:content-${encodeURIComponent(path)}`,
        }}
      >
      <Tabs.Context>{(tabs) => <Layout
        tabs={projects.active() === null ? {} : { ...tabs().getContentProps({ value: projects.active()! }), "aria-label": activeTab()?.project.name }}
        widths={widths}
        onOverlaid={frame.setOverlaid}
        railOpen={projects.tabs().length > 0}
        busy={activeBusy()}
        shelfPlacement={{ maximised: frame.maximised(), onMaximise: frame.toggleMaximise, open: frame.open(), peeking: frame.peeking(), covering: frame.covering(), rendered: frame.rendered(), shown: frame.shown(), animated: frame.animated(), keyed: frame.keyed(), folding: frame.folding(), reducedMotion: props.reducedMotion(), onClose: source => shelfFocus.toggle(source), onSettle: frame.settle, attach: frame.attach, sliding: frame.sliding() }}
        header={
          <WindowBar
            app={props.app}
            onFailure={setWindowFailure}
            covered={settingsOpen()}
            project={renamingProjects().get(projects.active() ?? "")?.name ?? activeTab()?.project.name}
            rail={railOf(projects.active() ?? "")}
            notice={<Toasts queue={toasts} />}
            next={<NextSlot queue={next.queue()} entries={next.entries()} current={next.current()} now={Date.now} onPick={next.pick} onTerminal={next.openTerminal} done={next.done} onLater={next.later} />}
          >
            <Show when={projects.tabs().length > 0}><Strip
              tabs={stripTabs()}
              active={projects.active()}
              onSelect={projects.select}
              onMark={jumpTo}
              onRename={renameProject}
              onClose={(path) => projects.close(path)}
              onReorder={projects.reorder}
              alerts={projectAlerts}
              onChoose={() => void projects.choose()} onDay={(path, call) => void dayCall(connectionOf(path), call)}
              app={props.app}
            /></Show>
          </WindowBar>
        }
        railToggle={railToggle()}
        railPeeking={railPeeking()}
        railSlide={railSlide.motion()}
        railStrip={<InProject open={activeConnection()} failure={activeFailure()}>{() => <RailStrip />}</InProject>}
        rail={
            <Show when={projects.tabs().length > 0} fallback={<EmptyRail />}>
              <InProject open={activeConnection()} failure={activeFailure()}>
                {() => (
                  <>
                    <Rail {...(railToggle() ? { toggle: railToggle()! } : {})} />
                  </>
                )}
              </InProject>
            </Show>
        }
        centre={
          <div class="storage-center">
          <For each={drafts.paths?.() ?? keys()}>{path => {
            const undo = deletionToasts(drafts(path).undo, toasts, path);

            const failure = () => projects.active() === path ? undo.feedbackFailure() : null;

            return <FloatingLine class="todo-undo" message={failure()} dismiss={undo.dismiss} action={<Show when={undo.uncertain()}><BusyButton kind="quiet" busy={undo.pending()} busyLabel={copy.retrying} onClick={() => undo.retryDelete()}>{copy.todoDeleteRetry}</BusyButton></Show>} />;
          }}</For>
          <div class="centre-frame">
          <div class={{ "settings-center-content": true, "share-guest": props.guest !== undefined }} inert={settingsOpen()} style={{ visibility: settingsOpen() ? "hidden" : "visible" }}>
          <Show when={props.guest}>{guest => <InProject open={activeConnection()}>{open => <Loading><GuestShare app={open.app} guest={guest()} onFailure={message => setNativeFailure({ message })} /></Loading>}</InProject>}</Show>
          <Show when={projects.tabs().length > 0} fallback={<ChooseProject app={props.app} onOpen={path => void projects.open(path)} failure={projects.failure()} onChoose={() => void projects.choose()} onRetry={projects.readFailure() ? () => void projects.reload() : undefined} />}>
            <ProjectCentre panes={panes} open={activeConnection()} failure={activeFailure()} retry={() => void projects.reopen(projects.active()!)}>
              <AskBar />
              <Feedback notify={toasts.notify} />
              <Switcher notify={toasts.notify} onFailure={setJumpFailure} onOpen={() => { if (frame.open() && frame.overlaid()) shelfFocus.toggle("key"); }} />
            </ProjectCentre>
          </Show>
          </div>
          <Show when={forkAsked()}><Loading><ForkSheet app={props.app} open={forkOpen()} sources={forkSources} onClose={() => setForkOpen(false)} /></Loading></Show>
          </div>
          </div>
        }
        cover={<UpdatesHost app={props.app} notify={toasts.notify}><AppSettings app={props.app} project={() => projects.active()} connectionOf={connectionOf} view={settingsView} navigation={() => {
            const open = activeConnection();

            return `${projects.active()}\n${open?.rail.selected()}`;
          }} /></UpdatesHost>}
        covered={settingsOpen()}
        shelfTabs={<Tabs.RootProvider value={shelfTabs} style={{ display: "contents" }} onKeyDown={shelfFocus.moveFocus}>
          <Show when={frame.rendered()}><InProject open={activeConnection()} failure={activeFailure()} failed={() => <ShelfTabs frame={frame} onToggle={shelfFocus.toggle} />}>
            {() => <ProjectShelfTabs frame={frame} onToggle={shelfFocus.toggle} />}
          </InProject></Show>
        </Tabs.RootProvider>}
        shelf={
          <Tabs.RootProvider value={shelfTabs} id="shelf-panels" lazyMount unmountOnExit style={{ display: "contents" }} onKeyDown={shelfFocus.moveFocus}>
            <Show when={projects.tabs().length > 0} fallback={<Show when={frame.rendered()}><Tabs.Content value={frame.tab()} class="shelf-panel"><EmptyShelf /></Tabs.Content></Show>}>
              <InProject open={activeConnection()} failure={activeFailure()} failed={() => <Tabs.Content value={frame.tab()} class="shelf-panel" />}>
                {() => <Show when={frame.rendered()}><Shelf open={frame.open} /></Show>}
              </InProject>
            </Show>
          </Tabs.RootProvider>
        }
        overlay={
          <>
            <InProject open={activeConnection()} failure={activeFailure()}>
              {(open) => {
                createLeader(open);

                return (
                  <>
                    <DrawerHost drawer={open.drawer} reducedMotion={open.reducedMotion} /><PadCentre />
                    <BoardCentre /><InboxKey />
                  </>
                );
              }}
            </InProject>
            <ProjectPicker projects={projects} />
            <InProject open={captureOwner()}>{(open) => <Capture open={captureOpen()} onOpenChange={setCaptureOpen} onNativeOpen={shown => setCaptureConnection(shown ? open : undefined)} onFile={() => { if (!frame.open()) shelfFocus.toggle("key"); frame.setTab("todos"); }} />}</InProject>
            <Help projectOpen={activeConnection() != null} />
          </>
        }
      />}</Tabs.Context>
      </Tabs.Root>
    </Show></WritingContext></ToastQueueContext></ProjectDraftsContext></DisplayClockContext></SharingContext></ReducedMotionContext>
  );
};
