import { isDoor } from "./doorNode";
import { createContext, createEffect, createRoot, createSignal, flush, getOwner, onCleanup, runWithOwner, untrack, useContext, type Accessor, type Owner } from "solid-js";
import { createHeld } from "./held";
import { createTodoUndo } from "./undo";
import type { RpcMethodName } from "@contracts/methods";
import { retryRead } from "../app/seam";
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
import { createChangePlaces } from "./changePlaces";
import { createLinkSets } from "./linkSets";
import { createMadeItems } from "./madeItems";
import type { MadeItems } from "./madeItems";
import type { LinkSets } from "./linkSets";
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

type ProjectDrafts = Drafts & {
  undo: ReturnType<typeof createTodoUndo>;
  importing: ReturnType<typeof createImport> | null;
  settingsView: SettingsViewState;
  /** Surface-owned identity extraction, installed independently of the original editor.
   * App-run lifetime; facts come from the inspected connection, never a captured old one.
   */
  registerRecovery(surface: string, resolve: Recovery): void;
  availability(draft: Draft, facts: Parameters<Recovery>[1]): Availability;
};

/** App-run ownership, keyed by the original path, survives connection/editor teardown.
 * Surface owners use connected.drafts for complete forms and captured submission revisions;
 * never construct another draftStorage for a connected Project. No operation delivers work.
 */
export const createProjectDrafts = (): ((path: string) => ProjectDrafts) & { paths?: Accessor<string[]> } => {
  const projects = new Map<string, ProjectDrafts>();

  // A Project's holder is made on first use, which can be inside a component or a memo.
  const [paths, setPaths] = createSignal<string[]>([], { ownedWrite: true });

  const forProject = (path: string): ProjectDrafts => {
    const existing = projects.get(path);

    if (existing) return existing;

    const storage = draftStorage(path);
    // Surfaces register from their bodies.
    const [recovery, setRecovery] = createSignal<Record<string, Recovery | undefined>>({}, { ownedWrite: true });

    const holder: ProjectDrafts = {
      undo: createTodoUndo(),
      importing: null,
      settingsView: createSettingsView(),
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

/** Everything a region of an open Project reads: the Project and its live connection to the Daemon. */
export type ConnectedProject = ProjectView & {
  project: Project;
  /** App-owned across surface disposal and connection replacement; keyed by original path. */
  drafts: ProjectDrafts;
  app: AppSeam;
  events: Events;
  rail: RailState;
  /** RF8741a: the failure line of each Row whose removal failed in the background. */
  removalFailures: ReturnType<typeof createRemovalFailures>;
  loads: ReturnType<typeof createAgentLoads>;
  /** EP8: each Extension's current panel. */
  panels: Panels;
  held: ReturnType<typeof createHeld>;
  /** U3566: the Agents whose latest finish the user has not viewed. */
  unseen: UnseenState;
  /** U3744: the Workstreams waiting to start. */
  queue: QueueView;
  /** U7211: the Agents with unfinished work, and the user's choice to resume it. */
  continuation: Continuation;
  importing: ReturnType<typeof createImport>;
  worktrees: ReturnType<typeof createWorktreeState>;
  /** LH4: each Agent's link set for the header. */
  links: LinkSets;
  made: MadeItems;
  /** U7186c: what each Agent owns, for the Rail icon and the Changes view. */
  owned: ReturnType<typeof createOwnedChanges>;
  /** U7672d: each Agent's Changes view choice. */
  /** U7675f: each Agent's open file and every file's place in the Changes view. */
  changePlaces: ReturnType<typeof createChangePlaces>;
  /** MC3, MC15: the Machines Agents run on. */
  machines: ReturnType<typeof createMachines>;
  phone: ReturnType<typeof createPhoneView>;
  refused: ReturnType<typeof createRefused>;
  drawer: DrawerState;
  padCentre: PadCentreState;
  /** U504: the Asks the user sent and where each part went. */
  asks: AsksState;
  routing: AskRouting | undefined;
  /** U3780: the notes waiting for each Agent. */
  notes: NoteQueue;
  /** U3764: the Project settings view in the centre. */
  settingsView: SettingsViewState;
  reducedMotion: Accessor<boolean>;
  /** Milliseconds since the epoch, refreshed on a coarse tick; for elapsed times. */
  now: Accessor<number>;
  /** S11: set when the Daemon is not the one the App was built with; read once, at connect. */
  contractNotice: string | null;
  /** How the Daemon ended, once it has; from then on every call fails, so no region sends one. */
  daemonExit: Accessor<DaemonExit | null>;
  /** Disposes connection-owned reads and X17 scheme updates when the connection ends. */
  stopTerminalScheme: () => void;
  terminalScheme: Awaited<ReturnType<typeof syncTerminalScheme>>;
};

// Explicit read allowlist: subscriptions, cursor acknowledgments and commands never replay.
const reads = new Set<RpcMethodName>([
  "daemon.ping", "daemon.methods", "rail.tree", "terminal.list",
  "terminal.snapshot", "terminal.screen", "terminal.read", "terminal.search",
  "todo.list", "todo.get", "todo.listHanded", "todo.getHistory", "todo.comments",
  "todo.unread", "todo.refs", "todo.deletion", "pad.list", "pad.read", "pad.getDeletion",
  "agent.worktreeState", "machine.list", "agent.changedFiles", "agent.callPaths", "agent.ownedChanges", "agent.dir", "agent.remoteMain", "agent.compareFile", "agent.spawnPrompt",
  "agent.links", "agent.made", "agent.instructions", "agent.context", "agent.brief", "agent.skills", "agent.digest", "agent.extras",
  "project.get", "project.resources", "models.list", "import.list", "project.importDiscover",
  "message.get", "message.list", "message.reconcileWork",
  "route.list", "ask.list",
  "deliverable.list", "deliverable.get", "deliverable.resolve", "link.read",
  "provenance.history", "provenance.touched",
  "workstream.queue",
]);

/** The unseen marks of a Project whose Rail has not settled: none, in the place the settled ones will fill. */
const pendingUnseen = (settled: Accessor<UnseenState | null>): UnseenState => ({
  of: id => settled()?.of(id) ?? false,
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
  /** U3566: whether the selected Agent's pane is displayed in a visible, focused, active window. */
  viewing: Accessor<boolean> = () => true,
  clock: Accessor<number> = now,
  routing?: AskRouting,
  /** Opens the Shelf on a tab when a request is made. */
  openShelf?: ShelfRequest,
  /** What the connection's children belong to, so a caller inside an effect apply (which has no ambient owner) can still parent them; none means they belong to nobody and end with their stop. */
  lifetime: Owner | null = null,
): Promise<ConnectedProject> => {
  drafts.undo.reconnect(app);
  const original = app;

  notesFor(original, project.path, drafts);

  const rpc: AppSeam["rpc"] = (method, params) => {
    if (!reads.has(method)) return original.rpc(method, params);

    const captured = structuredClone(params);

    return retryRead(() => original.rpc(method, captured));
  };

  app = { ...app, rpc, get showContextMenu() { return original.showContextMenu; } };
  // Preserve the Project-owned Notes lookup for observers using the original connection.
  notesFor(app, project.path, drafts);
  app = withAppSettings(app, id => rail.nodes.filter(isDoor).find(node => node.id === id)?.can_resume ?? false);
  let ended = false;
  let stopped = false;

  // Connection setup crosses awaits. Register teardown while its owner is still current,
  // including a tab closed before setup finishes, or its recovery resource would retain it.
  if (getOwner()) onCleanup(() => { ended = true; });

  // The Rail, unseen, queue and asks children run under this one root, with one stop; the connecting attempt's end does not stop it.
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

  // Issued before the subscription, so a seed that arms a failure after it never meets this call, and awaited beside it, so connecting takes no longer.
  const [contractNotice, terminalScheme, events, { createUnseen, unseenStorage }, { createQueue }] = await Promise.all([checkContract(app), syncTerminalScheme(app), connectEvents(app), import("./unseen"), import("./queue")]);

  if (ended) {
    terminalScheme.stop();
    stopChildren();

    throw closed();
  }

  // LH30: the Daemon learns the Links header preference on connecting and on each change.
  runWithOwner(children, () => createEffect(() => appSettings().linksHeader, on => { void app.rpc("agent.linksHeader", { on }).catch(cause => logFailure(copy.linksHeaderLog, cause)); }));

  // NA6: from here the Daemon can relay `action.list` and `action.run` to this window.
  serveActions(app).catch(error => logFailure(copy.actionsUnregistered, error));

  // U7956a: the notes the Agent has not yet been given turn Sent as their Messages land.
  inChildren(() => { const stop = notesFor(app, project.path, drafts).follow(events);

    onCleanup(stop);

    return stop;
  });

  const rail = inChildren(() => createRailState(app, events, storage, dismissalStorage(project.path), resumptionStorage(project.path)));

  drafts.undo.bindRail(direction => rail.drawHistory(direction));

  // The first `rail.tree` answer paints the Rail; the Project settles behind it.
  await rail.painted();

  if (ended) {
    terminalScheme.stop();
    stopChildren();

    throw closed();
  }

  // U6249d A13: held alerts are best-effort; a failed write goes to the log.
  const held = createHeld(project.path, cause => logFailure(copy.alertWriteLog, cause));
  const settingsView = drafts.settingsView;

  // Unseen replays finishes against the settled tree, so it is made once the Rail settles and reads as nothing unseen until then.
  const [settledUnseen, setSettledUnseen] = createSignal<UnseenState | null>(null, { ownedWrite: true });
  // oxlint-disable-next-line solid/reactivity -- the Accessor is read only inside the marks' own reads
  const unseen = pendingUnseen(settledUnseen);

  void rail.settled().then(() => {
    if (ended || stopped) return;

    setSettledUnseen(inChildren(() => createUnseen(() => rail.nodes, rail.selected, () => viewing() && !settingsView.open(), unseenStorage(project.path), { app, events, path: project.path, observedAt: clock() })));
  });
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

  // Import selections and pending acknowledgements share the App-owned Project lifetime.
  const importing = drafts.importing ?? createImport(app, project.path, onImported, drafts);

  importing.reconnect(app, onImported, rail.adding);
  drafts.importing = importing;


  const projectView = createProjectView(rail.selected, openShelf);
  const select = rail.select;

  // U8005b: another Agent closes Changes, and the sidebars come back, before it is selected.
  rail.select = (id, intent, focus) => {
    if (id !== untrack(rail.selected) && projectView.hasView("changes")) {
      projectView.hideView("changes", "pointer", { cut: false });
      flush();
    }

    // PM2f: picking a row closes the Map.
    if (id !== null && projectView.hasView("map")) projectView.hideView("map");

    select(id, intent, focus);
  };

  const selectedDoorName = () => {
    const selected = untrack(rail.selected);
    const node = rail.nodes.find(node => node.id === selected);

    return node && isDoor(node) ? node.name : null;
  };

  return { ...projectView, project, drafts, app, events, rail, removalFailures: inChildren(() => createRemovalFailures(events)), loads: inChildren(() => createAgentLoads(events)), panels: inChildren(() => createPanels(app, events)), held, terminalScheme, unseen, queue, continuation, importing, worktrees: createWorktreeState(app, rail, events, daemonExit), links: inChildren(() => createLinkSets(app, events, daemonExit)), made: inChildren(() => createMadeItems(app, events, daemonExit)), owned: inChildren(() => createOwnedChanges(app, events, daemonExit)), changePlaces: createChangePlaces(), machines: createMachines(app, now, daemonExit), phone: inChildren(() => createPhoneView(app, events, daemonExit)), refused: inChildren(() => createRefused(app, events, daemonExit)), drawer: createDrawer(), padCentre: createPadCentre(selectedDoorName, events), asks, routing, settingsView: drafts.settingsView, notes: createNoteQueue(app, events, daemonExit), reducedMotion, now, contractNotice, daemonExit, stopTerminalScheme: () => { stopped = true; stopChildren(); terminalScheme.stop(); } };
};

/** App-run authority for owners outside a connection, including Project tabs.
 * Resolve by the original Project path, even after its connection or tab closes.
 */
export const ProjectDraftsContext = createContext<ReturnType<typeof createProjectDrafts> | null>(null);

export const ConnectedProjectContext = createContext<ConnectedProject | null>(null);

export const useConnectedProject = (): ConnectedProject => {
  const connected = useContext(ConnectedProjectContext);

  if (!connected) throw new Error("no open Project: a region read the ConnectedProject outside one");

  return connected;
};

/** One value per Project, made for its first reader and disposed with its last. */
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

/** Consume only the creation requested for this surface, retaining its captured Home. */
export const useCreation = (kind: "todo" | "pad" | "terminal", consume: (home: string) => void) => {
  const connected = useConnectedProject();

  createEffect(() => connected.creation(), request => {
    if (request?.kind !== kind) return;

    connected.finishCreation();
    untrack(() => consume(request.home));
  });
};
