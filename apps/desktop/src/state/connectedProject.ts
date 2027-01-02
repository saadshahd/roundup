import { isDoor } from "./doorNode";
import { createContext, createEffect, createRoot, createSignal, flush, getOwner, onCleanup, runWithOwner, untrack, useContext, type Accessor, type Owner } from "solid-js";
import { createHeld } from "./held";
import { createTodoUndo } from "./undo";
import type { RpcMethodName } from "@contracts/methods";
import { retryRead } from "../app/seam";
import { readMayRepeat } from "../app/refusalCopy";
import { notesFor } from "../changes/notes";
import { appSettings, withAppSettings } from "../settings/preferences";
import { createImport } from "./importState";
import { draftStorage } from "./storage";
import { copy } from "./copy";
import { checkContract } from "../app/contractMatch";
import { serveActions } from "../keys/actions";
import { connectEvents } from "../app/events";
import type { Events } from "../app/events";
import type { AppSeam, DaemonExit, Project } from "../app/seam";
import { createDrawer } from "../drawer/drawer";
import type { DrawerState } from "../drawer/drawer";
import { createPadCentre, type PadCentreState } from "../drawer/padCentreState";
import { createWorktreeState } from "./worktrees";
import { createAgentLoads } from "./agentLoads";
import { createMacLoad } from "./overload";
import { createChangePlaces } from "./changePlaces";
import { createServers } from "./servers";
import type { Servers } from "./servers";
import { createOwnedChanges } from "../changes/owned";
import { createMachines } from "./machines";
import { createPhoneView } from "./phone";
import { createRefused } from "./refused";
import { createAsks } from "./asks";
import { createContinuation } from "./continuation";
import type { Continuation } from "./continuation";
import type { AsksState, AskRouting } from "./asks";
import { syncTerminalScheme } from "../terminal/scheme";
import { createRailState } from "./rail";
import type { captureFocus } from "../keys/focus";
import { createRemovalFailures } from "./removalFailures";
import { createPanels, type Panels } from "./panels";
import { dismissalStorage, resumptionStorage } from "./railStorage";
import type { UnseenState } from "./unseen";
import type { QueueView } from "./queue";
import { createSettingsView } from "./settingsView";
import type { SettingsViewState } from "./settingsView";
import { createNoteQueue } from "./noteQueue";
import type { NoteQueue } from "./noteQueue";
import { createProjectView } from "./projectView";
import type { ProjectView, ShelfRequest } from "./projectView";
import type { RailStorage } from "./railStorage";
import type { RailState } from "./rail";
import { logFailure } from "../app/log";

type Drafts = ReturnType<typeof draftStorage>;

type Draft = ReturnType<Drafts["list"]>[number];

type Availability = "available" | "unavailable" | "unverified";

type Recovery = (draft: Draft, facts: {
  rail: Pick<RailState, "nodes" | "terminals" | "terminalExit" | "failure">;
  daemonExit: Accessor<DaemonExit | null>;
}) => Availability;

export type BubblesAtExit = {
  order: readonly string[];
  focused: { id: string; focus: ReturnType<typeof captureFocus> } | null;
  fromRoot: readonly { id: string; listed: boolean }[];
  openedHere: readonly string[];
  lastFocused: string | null;
};

type ProjectDrafts = Drafts & {
  undo: ReturnType<typeof createTodoUndo>;
  importing: ReturnType<typeof createImport> | null;
  settingsView: SettingsViewState;
  bubblesAtExit: BubblesAtExit | null;
  registerRecovery(surface: string, resolve: Recovery): void;
  availability(draft: Draft, facts: Parameters<Recovery>[1]): Availability;
};

export const createProjectDrafts = (): ((path: string) => ProjectDrafts) & { paths?: Accessor<string[]> } => {
  const projects = new Map<string, ProjectDrafts>();

  const [paths, setPaths] = createSignal<string[]>([], { ownedWrite: true });

  const forProject = (path: string): ProjectDrafts => {
    const existing = projects.get(path);

    if (existing) return existing;

    const storage = draftStorage(path);
    const [recovery, setRecovery] = createSignal<Record<string, Recovery | undefined>>({}, { ownedWrite: true });

    const holder: ProjectDrafts = {
      undo: createTodoUndo(),
      importing: null,
      settingsView: createSettingsView(),
      bubblesAtExit: null,
      editor: storage.editor,
      recoverable: storage.recoverable,
      registerRecovery: (surface, resolve) => setRecovery(all => ({ ...all, [surface]: resolve })),
      availability: (draft, facts) => {
        if (draft.destination.surface === "terminal_selection") return "unavailable";

        return recovery()[draft.destination.surface]?.(draft, facts) ?? "unverified";
      },
      list: storage.list,
      problem: storage.problem,
      validate: storage.validate,
      edit: storage.edit,
      setSelection: storage.setSelection,
      submit: storage.submit,
      settle: storage.settle,
      discard: storage.discard,
      retry: storage.retry,
    };

    projects.set(path, holder);
    setPaths(all => [...all, path]);

    return holder;
  };

  return Object.assign(forProject, { paths });
};

export type ConnectedProject = ProjectView & {
  project: Project;
  drafts: ProjectDrafts;
  app: AppSeam;
  events: Events;
  rail: RailState;
  removalFailures: ReturnType<typeof createRemovalFailures>;
  loads: ReturnType<typeof createAgentLoads>;
  macLoad: ReturnType<typeof createMacLoad>;
  panels: Panels;
  held: ReturnType<typeof createHeld>;
  unseen: UnseenState;
  queue: QueueView;
  continuation: Continuation;
  importing: ReturnType<typeof createImport>;
  worktrees: ReturnType<typeof createWorktreeState>;
  servers: Servers;
  owned: ReturnType<typeof createOwnedChanges>;
  changePlaces: ReturnType<typeof createChangePlaces>;
  machines: ReturnType<typeof createMachines>;
  phone: ReturnType<typeof createPhoneView>;
  refused: ReturnType<typeof createRefused>;
  drawer: DrawerState;
  padCentre: PadCentreState;
  asks: AsksState;
  routing: AskRouting | undefined;
  notes: NoteQueue;
  settingsView: SettingsViewState;
  reducedMotion: Accessor<boolean>;
  now: Accessor<number>;
  contractNotice: string | null;
  daemonExit: Accessor<DaemonExit | null>;
  stopTerminalScheme: () => void;
  terminalScheme: Awaited<ReturnType<typeof syncTerminalScheme>>;
};

const reads = new Set<RpcMethodName>([
  "daemon.ping", "daemon.methods", "rail.tree", "terminal.list",
  "terminal.snapshot", "terminal.screen", "terminal.read", "terminal.search",
  "todo.list", "todo.get", "todo.listHanded", "todo.getHistory", "todo.comments",
  "todo.unread", "todo.refs", "todo.deletion", "pad.list", "pad.read", "pad.getDeletion",
  "agent.worktreeState", "machine.list", "agent.changedFiles", "agent.callPaths", "agent.ownedChanges", "agent.remoteMain", "agent.compareFile", "agent.spawnPrompt",
  "agent.servers", "agent.instructions", "agent.context", "agent.brief", "agent.skills", "agent.digest", "agent.extras",
  "project.get", "project.resources", "mac.load", "agent.loads", "models.list", "import.list", "project.importDiscover",
  "message.get", "message.list", "message.reconcileWork",
  "ask.list",
  "deliverable.list", "deliverable.get", "deliverable.resolve", "link.read",
  "provenance.history", "provenance.touched",
  "workstream.queue",
]);

const pendingUnseen = (settled: Accessor<UnseenState | null>): UnseenState => ({
  of: id => settled()?.of(id) ?? false,
  back: id => settled()?.back(id) ?? false,
  finishAt: id => settled()?.finishAt(id) ?? 0,
  publicationAt: id => settled()?.publicationAt(id) ?? null,
  publicationFailure: () => settled()?.publicationFailure() ?? null,
  publications: {
    records: () => settled()?.publications.records() ?? [],
    failure: () => settled()?.publications.failure() ?? null,
    loading: () => settled()?.publications.loading() ?? true,
    reload: () => settled()?.publications.reload(),
  },
  below: id => settled()?.below(id) ?? false,
  any: () => settled()?.any() ?? false,
});

export const connectProject = async (
  app: AppSeam,
  project: Project,
  reducedMotion: Accessor<boolean>,
  now: Accessor<number>,
  daemonExit: Accessor<DaemonExit | null> = () => null,
  storage?: RailStorage,
  drafts = createProjectDrafts()(project.path),
  viewing: Accessor<boolean> = () => true,
  clock: Accessor<number> = now,
  routing?: AskRouting,
  openShelf?: ShelfRequest,
  lifetime: Owner | null = null,
): Promise<ConnectedProject> => {
  drafts.undo.reconnect(app);
  const original = app;

  notesFor(original, project.path, drafts);

  const rpc: AppSeam["rpc"] = (method, params) => {
    if (!reads.has(method)) return original.rpc(method, params);

    const captured = structuredClone(params);

    return retryRead(() => original.rpc(method, captured), readMayRepeat);
  };

  app = { ...app, rpc, get showContextMenu() { return original.showContextMenu; } };
  notesFor(app, project.path, drafts);
  app = withAppSettings(app, id => rail.nodes.filter(isDoor).find(node => node.id === id)?.can_resume ?? false);
  let ended = false;
  let stopped = false;

  if (getOwner()) onCleanup(() => { ended = true; });

  let children: Owner | null = null;

  const stopChildren = runWithOwner(lifetime, () => createRoot(dispose => {
    children = getOwner();

    return dispose;
  }));

  const inChildren = <T,>(create: () => T): T => {
    const created = runWithOwner(children, create);

    if (created === undefined) throw new Error(copy.childCreatedNothing);

    return created;
  };

  const closed = () => new Error(copy.projectClosedDuringSetup(project.path));

  const [contractNotice, terminalScheme, events, { createUnseen, unseenStorage }, { createQueue }] = await Promise.all([checkContract(app), syncTerminalScheme(app), connectEvents(app), import("./unseen"), import("./queue")]);

  if (ended) {
    terminalScheme.stop();
    stopChildren();

    throw closed();
  }

  serveActions(app).catch(error => logFailure(copy.actionsUnregistered, error));

  inChildren(() => { const stop = notesFor(app, project.path, drafts).follow(events);

    onCleanup(stop);

    return stop;
  });

  const rail = inChildren(() => createRailState(app, events, storage, dismissalStorage(project.path), resumptionStorage(project.path)));

  drafts.undo.bindRail(direction => rail.drawHistory(direction));

  await rail.painted();

  if (ended) {
    terminalScheme.stop();
    stopChildren();

    throw closed();
  }

  const held = createHeld(project.path, cause => logFailure(copy.alertWriteLog, cause));
  const settingsView = drafts.settingsView;

  const [settledUnseen, setSettledUnseen] = createSignal<UnseenState | null>(null, { ownedWrite: true });
  // oxlint-disable-next-line solid/reactivity -- the Accessor is read only inside the marks' own reads
  const unseen = pendingUnseen(settledUnseen);

  void rail.settled().then(() => {
    if (ended || stopped) return;

    setSettledUnseen(inChildren(() => createUnseen(() => rail.nodes, rail.selected, () => viewing() && !settingsView.open(), unseenStorage(project.path), { app, events, path: project.path, observedAt: clock() })));
  });
  runWithOwner(children, () => createEffect(() => {
    if (!viewing() || settingsView.open()) return undefined;

    const node = rail.nodes.find(each => each.id === rail.selected());

    return node && isDoor(node) && (node.status?.kind === "error" || (node.status?.kind === "needs-you" && node.status.waiting?.stop === true)) && !rail.dismissed(node) ? node : undefined;
  }, node => {
    if (node) rail.dismiss(node);
  }));
  const queue = inChildren(() => createQueue(app, events, rail));
  const continuation = inChildren(() => createContinuation(app, project.path, () => rail.nodes, () => daemonExit() === null));

  const asks = inChildren(() => createAsks(app, events, { path: project.path, target: () => {
    if (!viewing() || settingsView.open() || daemonExit() !== null) return null;

    const node = rail.nodes.find(node => node.id === rail.selected());

    return node?.kind === "workstream" && node.terminal_id !== null ? node.id : null;
  } }, routing));

  const onImported = (id: string, agent: string | null) => {
    void rail.refresh().then(() => rail.select(agent ?? id));
  };

  const importing = drafts.importing ?? createImport(app, project.path, onImported, drafts);

  importing.reconnect(app, onImported, rail.adding);
  drafts.importing = importing;


  const projectView = createProjectView(rail.selected, openShelf);
  const select = rail.select;

  rail.select = (id, intent, focus) => {
    if (id !== untrack(rail.selected) && projectView.hasView("changes")) {
      projectView.hideView("changes", "pointer", { cut: false });
      flush();
    }

    if (id !== null && projectView.hasView("map")) projectView.hideView("map");

    select(id, intent, focus);
  };

  const selectedDoorName = () => {
    const selected = untrack(rail.selected);
    const node = rail.nodes.find(node => node.id === selected);

    return node && isDoor(node) ? node.name : null;
  };

  return { ...projectView, project, drafts, app, events, rail, removalFailures: inChildren(() => createRemovalFailures(events)), loads: inChildren(() => createAgentLoads(app, events)), macLoad: inChildren(() => createMacLoad(app, events, daemonExit)), panels: inChildren(() => createPanels(app, events)), held, terminalScheme, unseen, queue, continuation, importing, worktrees: createWorktreeState(app, rail, events, daemonExit), servers: inChildren(() => createServers(app, events, daemonExit)), owned: inChildren(() => createOwnedChanges(app, events, daemonExit, () => rail.nodes)), changePlaces: createChangePlaces(), machines: createMachines(app, now, daemonExit), phone: inChildren(() => createPhoneView(app, events, daemonExit)), refused: inChildren(() => createRefused(app, events, daemonExit)), drawer: createDrawer(), padCentre: createPadCentre(selectedDoorName, events), asks, routing, settingsView: drafts.settingsView, notes: createNoteQueue(app, events, daemonExit), reducedMotion, now, contractNotice, daemonExit, stopTerminalScheme: () => { stopped = true; stopChildren(); terminalScheme.stop(); } };
};

export const ProjectDraftsContext = createContext<ReturnType<typeof createProjectDrafts> | null>(null);

export const ConnectedProjectContext = createContext<ConnectedProject | null>(null);

export const useConnectedProject = (): ConnectedProject => {
  const connected = useContext(ConnectedProjectContext);

  if (!connected) throw new Error("no open Project: a region read the ConnectedProject outside one");

  return connected;
};

export function sharedPerProject<T>(make: (connected: ConnectedProject) => T): () => T {
  const shared = new WeakMap<ConnectedProject, { value: T; users: number; dispose: () => void }>();

  return () => {
    const connected = useConnectedProject();
    const entry = shared.get(connected) ?? runWithOwner(null, () => createRoot(dispose => ({ value: make(connected), users: 0, dispose })));

    shared.set(connected, entry);
    entry.users += 1;

    onCleanup(() => {
      entry.users -= 1;

      if (entry.users > 0) return;

      shared.delete(connected);
      entry.dispose();
    });

    return entry.value;
  };
}

export const useCreation = (kind: "todo" | "pad" | "terminal", consume: (home: string) => void) => {
  const connected = useConnectedProject();

  createEffect(() => connected.creation(), request => {
    if (request?.kind !== kind) return;

    connected.finishCreation();
    untrack(() => consume(request.home));
  });
};
