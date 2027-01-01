import { handoffTaker } from "./handoff";
import type { Size, TerminalPreparation } from "../terminal/emulator";
import { captureFocus } from "../keys/focus";
import { askOnce } from "../settings/warnings";
import { createItemFailure } from "./itemFailure";
import { copy } from "./copy";
import { saveViewer, viewer } from "../resize/viewer";
import PQueue from "p-queue";
import { sharedWhileWaiting } from "./sharedWhileWaiting";
import { createWantedRows } from "./wantedRows";
import { createRenaming } from "./renaming";
import { createEffect, createMemo, createRoot, createSignal, flush, latest, onCleanup, createStore, reconcile, snapshot, untrack } from "solid-js";
import type { Actor } from "@contracts/Actor";
import type { Status } from "@contracts/Status";
import type { RailNode } from "@contracts/agent/RailNode";
import type { StatusEvent } from "@contracts/agent/StatusEvent";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { createRenumberFeed, withExits } from "./renumber";
import type { Renumbering } from "./renumber";
import { attemptAfter, doorAttempt, doorTerminalId, isDoor, type DoorNode } from "./doorNode";
import { applyDerived } from "./railDerived";
import { defaultWorkstreamName } from "./defaultName";
import { ancestorsOf, inheritAside, foldedRows, liveFlips, quietWorkstreams, savedFlips, railTopology, railOrder, rowAfterRemoval, toggledFlips, type Flips, type RailTopology } from "./railTopology";
import type { RailSection, RailStorage, ResumptionStorage } from "./railStorage";
import { handleEvent, type EventHandlers, type Events } from "../app/events";
import { plainFailure } from "../app/refusalCopy";
import { unknownOutcomeLine } from "../app/failureOf";
import { outcomeOf, type AppSeam } from "../app/seam";

const doorFailureLine = (error: Error): string => outcomeOf(error) === "unknown" ? unknownOutcomeLine(error) : plainFailure(error);

const doorFailureOf = (error: Error, attempt: string | null) => ({ message: doorFailureLine(error), attempt, ...outcomeOf(error) === "unknown" && { unknown: true as const } });

export type ExitState = { kind: "code"; code: number } | { kind: "signal" } | { kind: "unknown" };

export const isRunning = (node: RailNode, exit: ExitState | null) =>
  isDoor(node) && exit === null && (node.kind === "agent" ? true : node.status?.kind !== "done");

const isTerminal = (item: RailNode | TerminalInfo): item is TerminalInfo => "incarnation" in item;

const failureKey = (item: RailNode | TerminalInfo): string | null => {
  if (isTerminal(item)) return item.status ? `terminal:${item.incarnation}:${item.status.since}` : null;

  if (!isDoor(item) || (item.status?.kind !== "error" && item.status?.kind !== "needs-you")) return null;

  return `${item.id}:${item.attempt ?? item.status.since}:${item.status_revision ?? item.status.since}`;
};

export type DismissalStorage = {
  read(): string[] | null;
  write(keys: string[]): Promise<string | null>;
};

export type RailState = {
  dismissed(item: RailNode | TerminalInfo): boolean;
  dismiss(item: RailNode | TerminalInfo): void;
  prepareTerminal?: (() => Promise<TerminalPreparation | undefined>) | undefined;
  revealTerminal?: ((id: string) => void) | undefined;
  /** Puts a live Terminal in the centre in the turn that selects its row, before the page follows. */
  placeTerminal?: ((id: string) => void) | undefined;
  commandFailure: ReturnType<typeof createItemFailure>;
  readonly nodes: readonly RailNode[];
  hide(ids: readonly string[]): () => void;
  keepApplied(id: string, place: RailPlace): void;
  drawExit(id: string, exit: ExitState | null): () => void;
  drawNew(kind: "agent" | "workstream", name: string, parent: string | null, selecting?: boolean): () => void;
  drawGroup(ids: readonly string[], name: string): () => void;
  keepRemoved(ids: readonly string[]): void;
  drawHistory(direction: "undo" | "redo"): (kept: boolean) => Promise<void>;
  draw(change: (tree: readonly RailNode[]) => readonly RailNode[], landing?: Landing): () => void;
  topology(): RailTopology;
  resumedAt(id: string): number | undefined;
  exitOf(node: RailNode): ExitState | null;
  terminals(): readonly TerminalInfo[];
  terminalsSettling(): boolean;
  setPrinted(id: string, printed: boolean): void;
  onRenumber(listener: (moves: Renumbering) => void): () => void;
  terminalExit(id: string): ExitState | null;
  exitedIds(): ReadonlySet<string>;
  launch(id: string): () => void;
  launching(id: string): boolean;
  doorPending(id: string): boolean;
  doorFailure(id: string): string | null;
  doorRetryable(id: string): boolean;
  startDoor(id: string): Promise<void>;
  retryDelivery(id: string): Promise<string | null>;
  dropUnsent(id: string): Promise<string | null>;
  resumeTurn(id: string): Promise<string | null>;
  continueHere(id: string): Promise<string | null>;
  createWorkstream(): Promise<void>;
  createNamedWorkstream(name: string): Promise<string | null>;
  workstreamCreating(): boolean;
  clearWorkstreamFailure(): void;
  selected(): string | null;
  terminalFocus(): ReturnType<typeof captureFocus>;
  restored(): boolean;
  collapsed(): ReadonlySet<string>;
  closedSections(): ReadonlySet<RailSection>;
  setSectionOpen(section: RailSection, open: boolean): void;
  toggleCollapsed(id: string): void;
  storageFailure(): string | null;
  clearStorageFailure(): void;
  unsavedDismissal(): string | null;
  retryDismissal(): void;
  clearUnsavedDismissal(): void;
  adding(): (id: string) => void;
  select(id: string | null, intent?: "open", focus?: ReturnType<typeof captureFocus>): void;
  shouldAcknowledgeAlerts(): boolean;
  nameOf(actor: Actor): string;
  pendingOf(id: string): PendingChange | null;
  keepAsked(id: string, change: PendingChange): void;
  placeOf(id: string): RailPlace | null;
  rename(id: string, name: string): Promise<void>;
  failure(): string | null;
  treeKnown(): boolean;
  refresh(options?: { terminals?: boolean }): Promise<void>;
  painted(): Promise<void>;
  settled(): Promise<void>;
};

export type PendingChange = { kind: "rename"; asked: string; base: string } | { kind: "remove" } | { kind: "move"; asked: RailPlace; base: RailPlace };

export type RailPlace = { parent: string | null; index: number };

const placeOf = (tree: readonly RailNode[], id: string): RailPlace | null => {
  const node = tree.find(each => each.id === id);

  return node === undefined ? null : { parent: node.parent, index: tree.filter(each => each.parent === node.parent).findIndex(each => each.id === id) };
};

export const movedTo = (tree: readonly RailNode[], id: string, place: RailPlace): RailNode[] => {
  const node = tree.find(each => each.id === id);

  if (node === undefined) return [...tree];
  const rest = tree.filter(each => each.id !== id);
  const siblings = rest.filter(each => each.parent === place.parent);
  const before = siblings[place.index];
  const last = siblings.at(-1);
  const at = before !== undefined ? rest.indexOf(before) : last !== undefined ? rest.indexOf(last) + 1 : place.parent === null ? rest.length : rest.findIndex(each => each.id === place.parent) + 1;

  const moved = [...rest.slice(0, at), { ...node, parent: place.parent }, ...rest.slice(at)];
  const sequence = moved.flatMap(each => each.parent === place.parent ? [each.id] : []);

  return moved.map(each => each.parent === place.parent && each.order !== sequence.indexOf(each.id) ? { ...each, order: sequence.indexOf(each.id) } : each);
};

const startingStatus = (since: number | undefined): Status => ({ kind: "working", label: "starting", since: since ?? Date.now(), finished: "0" });

const DOOR_START_BOUND_MS = 10_000;

const once = (run: () => void): (() => void) => {
  let done = false;

  return () => {
    if (done) return;
    done = true;
    run();
  };
};

let provisionalCount = 0;

const PROVISIONAL = "provisional-";

const nextProvisionalId = () => `${PROVISIONAL}${++provisionalCount}`;

export const isProvisional = (node: RailNode): boolean => node.id.startsWith(PROVISIONAL);

const provisionalRow = (tree: readonly RailNode[], kind: "agent" | "workstream", name: string, parent: string | null, id = nextProvisionalId()): DoorNode => {
  const door = {
    id,
    name,
    parent,
    order: tree.reduce((next, each) => each.parent === parent ? Math.max(next, each.order + 1) : next, 0),
    status: { kind: "working", label: "starting", since: Date.now(), finished: "0" } satisfies Status,
    attempt: null,
    status_revision: null,
    terminal_id: null,
    worktree: null,
    can_resume: false, has_conversation: false, feedback_drafts: 0, yolo: false,
    channel: null,
    stray: [],
    waits: [],
    model: null,
    effort: null,
    engine: null,
    work: null,
  };

  return kind === "agent" ? { ...door, kind, can_make_workstream: false, can_save_as_mode: false, can_continue_here: false, can_call_it_a_day: false, can_pick_up: false, can_switch_permissions: false } : { ...door, kind, auto: true };
};

type Landing = { kind: RailNode["kind"]; parent: string | null };

type Pending =
  | { kind: "hide"; ids: readonly string[] }
  | { kind: "draw"; change: (tree: readonly RailNode[]) => readonly RailNode[]; landing?: (Landing & { known: ReadonlySet<string> }) | undefined }
  | { kind: "launch"; id: string };

const shownOver = (tree: readonly RailNode[], pending: readonly Pending[]): readonly RailNode[] => {
  const hidden = new Set(pending.flatMap(each => each.kind === "hide" ? each.ids : []));
  const starting = new Set(pending.flatMap(each => each.kind === "launch" ? [each.id] : []));
  const claimed = new Set<string>();
  const shown = hidden.size === 0 ? tree : tree.filter(node => !hidden.has(node.id));

  const drawn = pending.reduce((rows, each) => {
    if (each.kind !== "draw") return rows;
    const { landing } = each;
    const arrived = landing && shown.find(node => !landing.known.has(node.id) && !claimed.has(node.id) && node.kind === landing.kind && node.parent === landing.parent);

    if (arrived) claimed.add(arrived.id);

    return arrived ? rows : each.change(rows);
  }, shown);

  return starting.size === 0 ? drawn : drawn.map(node => starting.has(node.id) && isDoor(node) ? { ...node, status: startingStatus(node.status?.since) } : node);
};

type Resumed = Parameters<ResumptionStorage["write"]>[0];

const createResumed = (stored: Resumed) => {
  const [resumed, setResumed] = createStore<Resumed>(stored);

  const record = (node: RailNode): boolean => {
    if (!isDoor(node) || node.status?.kind !== "working" || (resumed[node.id]?.attempt === node.attempt && resumed[node.id]?.since === node.status.since)) return false;
    const noted = { attempt: node.attempt, since: node.status.since };

    setResumed(draft => { draft[node.id] = noted; });

    return true;
  };

  const sync = (tree: readonly RailNode[]): boolean => {
    const gone = Object.keys(resumed).filter(id => !tree.some(node => node.id === id && isDoor(node) && node.attempt === resumed[id]?.attempt));

    for (const id of gone) setResumed(draft => { delete draft[id]; });

    return tree.filter(record).length > 0 || gone.length > 0;
  };

  return { resumed, record, sync };
};

const withAsked = (tree: readonly RailNode[], asked: Readonly<Record<string, PendingChange>>): RailNode[] => {
  const renamed = tree.map(node => {
    const change = asked[node.id];

    return change?.kind === "rename" ? { ...node, name: change.asked } : node;
  });

  return Object.entries(asked).reduce((shown, [id, change]) => change.kind === "move" ? movedTo(shown, id, change.asked) : shown, renamed);
};

const applyStatus = (tree: RailNode[], reported: StatusEvent) => {
  for (const row of tree) {
    if (isDoor(row) && row.id === reported.id && row.attempt === reported.attempt && row.status_revision !== null && BigInt(reported.status_revision) > BigInt(row.status_revision)) {
      row.status = reported.status;
      row.status_revision = reported.status_revision;
    }
  }
};

const withTerminalStatus = (listed: readonly TerminalInfo[], id: string, status: TerminalInfo["status"] | null): TerminalInfo[] => listed.map(terminal => {
  if (terminal.id !== id) return terminal;

  const { status: _previous, ...rest } = terminal;

  return status ? { ...rest, status } : rest;
});

const withPrinted = (listed: readonly TerminalInfo[], id: string, printed: boolean): readonly TerminalInfo[] =>
  listed.some(terminal => terminal.id === id && (terminal.printed ?? false) !== printed) ? listed.map(terminal => terminal.id === id ? { ...terminal, printed } : terminal) : listed;

const keepPrinted = (prior: readonly TerminalInfo[], listed: readonly TerminalInfo[]): TerminalInfo[] => {
  const unread = new Set(prior.flatMap(({ printed, incarnation }) => printed ? [incarnation] : []));

  return listed.map(({ printed, ...terminal }) => unread.has(terminal.incarnation) || (printed && terminal.running) ? { ...terminal, printed: true } : terminal);
};

const createTerminalList = () => {
  const [terminals, setTerminals] = createSignal<readonly TerminalInfo[]>([], { ownedWrite: true });

  return {
    terminals,
    setTerminals,
    setPrinted: (id: string, printed: boolean): void => { setTerminals(listed => withPrinted(listed, id, printed)); },
  };
};

const settledChange = (tree: readonly RailNode[], id: string, change: PendingChange): { failure: string | null } | null => {
  const node = tree.find(each => each.id === id);

  if (node === undefined) return { failure: null };

  if (change.kind === "move") {
    const place = placeOf(tree, id)!;

    if (place.parent === change.base.parent && place.index === change.base.index) return null;

    return { failure: place.parent !== change.asked.parent || place.index !== change.asked.index ? copy.moveDidNotApply : null };
  }

  if (change.kind !== "rename" || node.name === change.base) return null;

  return { failure: node.name !== change.asked ? copy.renameDidNotApply(change.asked, node.name) : null };
};

const settleAsked = (tree: readonly RailNode[], unconfirmed: Readonly<Record<string, PendingChange>>, forget: (id: string) => void, commandFailure: ReturnType<typeof createItemFailure>) => {
  for (const [id, change] of Object.entries(unconfirmed)) {
    const settled = settledChange(tree, id, change);

    if (settled === null) continue;
    forget(id);

    if (settled.failure !== null) commandFailure.show(settled.failure, id, "rail");
  }
};

const failureOf = (call: Promise<unknown>) => call.then(() => null, (error: Error) => plainFailure(error));

const deliveryActions = (app: AppSeam) => ({
  resumeTurn: (id: string) => failureOf(app.rpc("message.send", { to: id, kind: "note", body: copy.resumeNote, replyTo: null })),
  continueHere: (id: string) => failureOf(app.rpc("agent.continueHere", { id })),
  retryDelivery: (id: string) => failureOf(app.rpc("message.retryDelivery", { id })),
  dropUnsent: (id: string) => failureOf(app.rpc("message.dropUnsent", { id })),
});

const exitState = (code: number | null): ExitState => code === null ? { kind: "signal" } : { kind: "code", code };

export const createRailState = (app: AppSeam, events: Events, storage?: RailStorage, dismissals?: DismissalStorage, resumptions?: ResumptionStorage): RailState => {
  const [model, setModel] = createStore<{ tree: RailNode[]; exited: Record<string, number | null>; known: boolean }>({ tree: [], exited: {}, known: false });

  const [pending, setPending] = createSignal<readonly Pending[]>([]);

  const show = (change: Pending): (() => void) => {
    setPending(each => [...each, change]);

    return once(() => setPending(each => each.filter(other => other !== change)));
  };

  const removedRows: RailNode[][] = [];
  const redoneRows: RailNode[][] = [];
  const [exitsDrawn, setExitsDrawn] = createSignal<ReadonlyMap<string, { exit: ExitState | null }>>(new Map());

  const view = createMemo(() => inheritAside(shownOver(model.tree, pending())));

  const topology = createMemo(() => railTopology(view()));

  const { resumed, record: recordResumption, sync: syncResumptions } = createResumed(resumptions?.read() ?? {});

  const [doors, setDoors] = createStore<Record<string, { pending: boolean; observedLive: boolean; failure: { message: string; attempt: string | null; unknown?: true } | null }>>({});
  const { terminals, setTerminals, setPrinted } = createTerminalList();
  const renumberFeed = createRenumberFeed();
  const commandFailure = createItemFailure(id => model.tree.some(node => node.id === id), terminals);
  const [dismissedKeys, setDismissedKeys] = createSignal<ReadonlySet<string>>(new Set(dismissals?.read() ?? []));
  const [selected, setSelected] = createSignal<string | null>(null);
  const openingFocus = captureFocus();
  const [terminalFocus, setTerminalFocus] = createSignal(() => openingFocus);
  const [selectionIntent, setSelectionIntent] = createSignal<"select" | "open">("select");
  const [failure, setFailure] = createSignal<string | null>(null);
  const [workstreamCreating, setWorkstreamCreating] = createSignal(false);
  let wantedWorkstream: string | null = null;
  let workstreamUnknown: string | null = null;
  let selectionRevision = 0;
  let seenAtSelect: ReadonlySet<string> = new Set();

  const [flipped, setFlipped] = createSignal<Flips>(new Map());
  const quiet = createMemo(() => quietWorkstreams(view(), selected()));
  const collapsed = createMemo(() => foldedRows(quiet(), flipped()));

  createEffect(quiet, auto => { setFlipped(flips => liveFlips(flips, auto)); });

  const closedSections = createMemo((): ReadonlySet<RailSection> => new Set(viewer().sections));
  const [restored, setRestored] = createSignal(false);
  const [storageFailure, setStorageFailure] = createSignal<string | null>(null);
  const [unsaved, setUnsaved] = createSignal<{ key: string; name: string }[]>([]);
  let firstTree = true;

  const save = async (layout: Parameters<RailStorage["write"]>[0]) => {
    setStorageFailure(await storage?.write(layout) ?? null);
  };

  const saveResumptions = async () => { await resumptions?.write({ ...snapshot(resumed) }); };

  const reveal = (id: string | null): string[] => {
    const above = new Set(id === null ? [] : untrack(() => ancestorsOf(topology(), id)));

    if (untrack(() => topology().deferred[topology().index.get(id ?? "") ?? -1] === true)) saveViewer({ later: true });

    return [...setFlipped(flips => id === null ? flips : new Map([...flips].filter(([workstream]) => !above.has(workstream)))).keys()];
  };

  const [unconfirmed, setAsked] = createStore<Record<string, PendingChange>>({});

  const reconcileAsked = (tree: readonly RailNode[]) => settleAsked(tree, unconfirmed, id => setAsked(draft => { delete draft[id]; }), commandFailure);

  const queue = new PQueue({ concurrency: 1 });
  const [fetchingNow, setFetchingNow] = createSignal(false, { ownedWrite: true });

  queue.on("active", () => setFetchingNow(true));
  queue.on("idle", () => setFetchingNow(false));

  const select = (id: string | null, focus = captureFocus(true), intent?: "open"): void => {
    selectionRevision++;
    seenAtSelect = new Set(untrack(() => latest(() => model.tree.map(node => node.id))));
    const next = id !== null && (id.startsWith(PROVISIONAL) || untrack(() => latest(() => model.tree.some((node) => node.id === id)))) ? id : null;

    setTerminalFocus(() => focus);
    setSelectionIntent(intent ?? "select");
    setRestored(false);
    setSelected(next);

    if (!next?.startsWith(PROVISIONAL)) save({ selected: next, collapsed: reveal(next) });
  };

  const hasLiveTerminal = (node: RailNode) => isDoor(node) && node.terminal_id !== null && !(node.terminal_id in model.exited);

  const fetchTree = async () => {
    const tree = await app.rpc("rail.tree", null);
    const before = model.tree.map(node => ({ ...node }));

    flush(() => reconcileAsked(tree));
    setModel(draft => { reconcile(withAsked(tree, snapshot(unconfirmed)), "id")(draft.tree); draft.known = true; });
    const resumptionChanged = syncResumptions(tree);

    settleDoors(tree);
    settleSelection(tree, before);

    if (resumptionChanged) await saveResumptions();

    flush();
    openWanted(tree);
  };

  const settleDoors = (tree: readonly RailNode[]) => {
    for (const node of tree) {
      if (doors[node.id]?.pending && hasLiveTerminal(node)) setDoors(draft => { draft[node.id]!.observedLive = true; });
      const failed = doors[node.id]?.failure;

      if (failed && (hasLiveTerminal(node) || attemptAfter(node, failed.attempt))) {
        setDoors(draft => { draft[node.id]!.failure = null; });
        commandFailure.acknowledge(node.id);
      }
    }
  };

  const reselect = (tree: readonly RailNode[], before: readonly RailNode[]) => {
    const id = selected();

    if (id === null || id.startsWith(PROVISIONAL) || tree.some((node) => node.id === id)) return;

    const taker = handoffTaker(before, tree, id, seenAtSelect) ?? rowAfterRemoval(before, railOrder(before).map(node => node.id), id, id, each => tree.some(node => node.id === each && node.visibility !== "internal"));

    if (taker !== undefined) select(taker, terminalFocus(), selectionIntent() === "open" ? "open" : undefined);
    else {
      setSelected(null);
      save({ selected: null, collapsed: [...flipped().keys()] });
    }
  };

  const settleSelection = (tree: readonly RailNode[], before: readonly RailNode[]) => {
    if (firstTree) {
      firstTree = false;
      const saved = storage?.read();

      if (saved) {
        const chosen = tree.some((node) => node.id === saved.selected) ? saved.selected : null;

        flush();
        setSelected(chosen);
        seenAtSelect = new Set(tree.map(node => node.id));
        setFlipped(savedFlips(tree, saved.collapsed, chosen));
        setRestored(chosen !== null);
        save({ selected: chosen, collapsed: reveal(chosen) });
      }
    } else reselect(tree, before);
  };

  const wantedRows = createWantedRows(() => untrack(() => latest(() => model.tree)), () => selectionRevision, select, selected);

  const openWanted = (tree: readonly RailNode[]) => {
    const wanted = wantedWorkstream;

    wantedRows.settle(tree);

    if (wanted !== null && tree.some((node) => node.id === wanted)) {
      wantedWorkstream = null;

      flush();
      setWorkstreamCreating(false);
      void startDoor(wanted, false);
    }
  };

  const fetchTerminals = async () => {
    const listed = await app.rpc("terminal.list", null);
    const moves = renumberFeed.reconcile(untrack(terminals), listed);

    setTerminals(prior => keepPrinted(prior, listed));
    setModel(draft => { draft.exited = withExits(draft.exited, moves, listed); });

    if (moves.size > 0) void fetching(fetchTree);
  };

  const showTerminal = (id: string): void => {
    const owner = model.tree.find((node) => isDoor(node) && node.terminal_id === id)?.id ?? terminals().find((terminal) => terminal.id === id)?.owner;

    if (owner && owner !== selected() && model.tree.some((node) => node.id === owner)) select(owner);
  };

  const fetching = sharedWhileWaiting(queue, async (work: () => Promise<void>) => {
    try {
      await work();
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    }
  });

  const handlers: EventHandlers = {
    "rail.changed": () => void fetching(fetchTree), "feedback.drafted": () => void fetching(fetchTree),
    "rail.nodesChanged": ({ data }) => data.some(row => !model.tree.some(node => node.id === row.id)) ? void fetching(fetchTree) : setModel(draft => applyDerived(draft.tree, data)),
    "rail.renamed": ({ data }) => {
      reconcileAsked(model.tree.filter(node => node.id === data.id).map(node => ({ ...node, name: data.name })));
      setModel(draft => { for (const node of draft.tree) if (node.id === data.id) node.name = data.name; });
    },
    "agent.status": ({ data }) => {
      // SAFETY: the updater below assigns it; flow analysis does not follow an assignment made inside a callback.
      let node = undefined as RailNode | undefined;

      setModel(draft => {
        applyStatus(draft.tree, data);

        const written = draft.tree.find(row => row.id === data.id);

        node = written && snapshot(written);
      });

      if (node && recordResumption(node)) void saveResumptions();
    },
    "agent.toolCall": ({ data }) => setModel(draft => { for (const node of draft.tree) if (node.id === data.id && isDoor(node)) node.tool_call = data.call; }),
    "terminal.changed": () => void renumberFeed.track(fetching(fetchTerminals)),
    "terminal.shown": ({ data }) => showTerminal(data.id), "terminal.printed": ({ data }) => setPrinted(data.id, true),
    "terminal.status": ({ data: { id, status } }) => setTerminals(listed => withTerminalStatus(listed, id, status)),
    "terminal.exited": ({ data }) => setModel(draft => { draft.exited[data.id] = data.code; }),
  };

  const boundedStart = (id: string, size?: Size): Promise<RailNode> => {
    const { promise: expiry, reject } = Promise.withResolvers<never>();
    const timer = setTimeout(() => reject(new Error(unknownOutcomeLine(new Error()))), DOOR_START_BOUND_MS);

    return Promise.race([app.rpc("rail.startDoor", { id, ...size }), expiry]).finally(() => clearTimeout(timer));
  };

  const startDoor = async (id: string, focus = true): Promise<void> => {
    if (doors[id]?.pending) return;

    if (focus && selected() === id) {
      setTerminalFocus(() => captureFocus(true));
      setRestored(false);
    }

    setDoors(draft => { draft[id] = { pending: true, observedLive: false, failure: null }; });
    const release = state.launch(id);

    let prepared: TerminalPreparation | undefined;

    try {
      if (selected() === id) prepared = await state.prepareTerminal?.();
      const node = await boundedStart(id, prepared?.size);

      if (doorTerminalId(node)) prepared?.bind(doorTerminalId(node)!);
      commandFailure.acknowledge(id);
      await fetching(fetchTree);
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      await fetching(fetchTree);
      const node = model.tree.find((each) => each.id === id);

      if (node && !hasLiveTerminal(node) && !doors[id]?.observedLive) {
        setDoors(draft => { draft[id]!.failure = doorFailureOf(error, doorAttempt(node)); }); commandFailure.show(doorFailureLine(error), id, "pane", null, outcomeOf(error) === "unknown");
      }
    } finally {
      prepared?.dispose();
      setDoors(draft => { draft[id]!.pending = false; });
      release();
    }
  };

  const makeWorkstream = (named: string | null): Promise<string | null> => {
    const params = { name: named ?? defaultWorkstreamName(model.tree), parent: null };

    const create = async (): Promise<string | null> => {
      if (workstreamCreating()) return null;
      setWorkstreamCreating(true);
      const lift = state.drawNew("workstream", params.name, null);

      try {
        if (workstreamUnknown !== null && !await askOnce(app, "new-workstream-again", { title: copy.newWorkstreamTitle, message: `${copy.terminalOutcomeUnknown}${workstreamUnknown}`, okLabel: copy.newWorkstreamTitle, cancelLabel: copy.keep })) return workstreamUnknown;

        const added = wantedRows.adding();

        wantedWorkstream = (await app.rpc("rail.createWorkstream", params)).id;
        added(wantedWorkstream);
        workstreamUnknown = null;
        commandFailure.acknowledge(null);
        await state.refresh();

        return null;
      } catch (error) {
        if (!(error instanceof Error)) throw error;

        workstreamUnknown = outcomeOf(error) === "unknown" ? plainFailure(error) : null;

        if (named !== null) return plainFailure(error);
        commandFailure.show(`${copy.newWorkstreamTitle}: ${workstreamUnknown !== null ? copy.terminalOutcomeUnknown : ""}${plainFailure(error)}`, null, "rail", () => { void create(); });

        return plainFailure(error);
      } finally {
        lift();

        if (wantedWorkstream === null) setWorkstreamCreating(false);
      }
    };

    return create();
  };

  const createWorkstream = async (): Promise<void> => { await makeWorkstream(null); };

  onCleanup(events.subscribe((event) => {
    if (queue.size + queue.pending === 0) handleEvent(handlers, event);
    else void queue.add(() => handleEvent(handlers, event));
  }));
  const { promise: painted, resolve: paint } = Promise.withResolvers<void>();
  const fetchAll = async (): Promise<void> => { await Promise.all([fetchTree().finally(paint), fetchTerminals()]); };

  void untrack(() => fetching(fetchAll));

  const state: RailState = {
    resumedAt: id => resumed[id]?.since,
    commandFailure,
    terminals, setPrinted,
    terminalsSettling: renumberFeed.settling, onRenumber: renumberFeed.subscribe,
    exitedIds: () => new Set(Object.keys(model.exited)),
    terminalExit: (id) => id in model.exited ? exitState(model.exited[id] ?? null) : null,
    launch: id => show({ kind: "launch", id }),
    launching: id => pending().some(each => each.kind === "launch" && each.id === id),
    doorPending: (id) => doors[id]?.pending ?? false,
    doorFailure: (id) => doors[id]?.failure?.message ?? null,
    doorRetryable: (id) => doors[id]?.failure != null && !doors[id]!.failure!.unknown,
    startDoor,
    ...deliveryActions(app),
    adding: wantedRows.adding,
    createWorkstream,
    createNamedWorkstream: name => makeWorkstream(name),
    workstreamCreating,
    clearWorkstreamFailure: () => commandFailure.acknowledge(null),
    topology,
    get nodes() {
      return view();
    },
    hide: ids => show({ kind: "hide", ids }),
    draw: (change, landing) => show({ kind: "draw", change, landing: landing && { ...landing, known: new Set(model.tree.map(node => node.id)) } }),
    keepRemoved: ids => {
      const rows = model.tree.filter(node => ids.includes(node.id)).map(node => ({ ...node }));

      if (rows.length > 0) removedRows.push(rows);
    },
    drawHistory: direction => {
      const [from, to] = direction === "undo" ? [removedRows, redoneRows] : [redoneRows, removedRows];
      const rows = from.pop();

      if (rows === undefined) return async () => undefined;
      to.push(rows);

      const lift = state.draw(tree => {
        const kept = tree.filter(node => !rows.some(row => row.id === node.id));

        return direction === "undo" ? [...kept, ...rows] : kept;
      });

      return async kept => {
        if (!kept) { to.pop(); from.push(rows); }

        try { await state.refresh(); } finally { lift(); }
      };
    },
    drawNew: (kind, name, parent, selecting = false) => wantedRows.drawn(selecting, kind, parent, nextProvisionalId(), id => state.draw(tree => [...tree, provisionalRow(tree, kind, name, parent, id)], { kind, parent })),
    drawGroup: (ids, name) => state.draw(tree => {
      const first = tree.find(each => ids.includes(each.id));
      const row = { ...provisionalRow(tree, "workstream", name, first?.parent ?? null), order: first?.order ?? 0 };

      return [...tree.map(each => ids.includes(each.id) ? { ...each, parent: row.id } : each), row];
    }, { kind: "workstream", parent: model.tree.find(each => ids.includes(each.id))?.parent ?? null }),
    drawExit: (id, exit) => {
      const mark = { exit };

      setExitsDrawn(marks => new Map(marks).set(id, mark));

      return () => setExitsDrawn(marks => marks.get(id) !== mark ? marks : new Map([...marks].filter(([key]) => key !== id)));
    },
    keepApplied: (id, place) => setModel(draft => { reconcile(movedTo(snapshot(model.tree), id, place), "id")(draft.tree); }),
    exitOf: (node) => {
      const drawnExit = exitsDrawn().get(node.id);

      if (drawnExit !== undefined) return drawnExit.exit;

      if (!isDoor(node) || node.terminal_id === null) return { kind: "unknown" };

      return node.terminal_id in model.exited ? exitState(model.exited[node.terminal_id] ?? null) : null;
    },
    pendingOf: (id) => unconfirmed[id] ?? null,
    placeOf: (id) => placeOf(model.tree, id),
    rename: (id, name) => renaming.rename(id, name),
    keepAsked: (id, change) => {
      setAsked(draft => { draft[id] = change; });

      if (change.kind === "rename") setModel(draft => { for (const node of draft.tree) if (node.id === id) node.name = change.asked; });
      else if (change.kind === "move") setModel(draft => { reconcile(movedTo(snapshot(model.tree), id, change.asked), "id")(draft.tree); });
    },
    failure, treeKnown: () => model.known,
    dismissed: (item) => {
      const key = failureKey(item);

      return "settled" in item && item.settled === true || key !== null && dismissedKeys().has(key);
    },
    dismiss: (item) => {
      const key = failureKey(item);

      if (key === null) return;
      let next!: ReadonlySet<string>;

      setDismissedKeys(keys => next = new Set(keys).add(key));
      void dismissals?.write([...next]).then(problem => { if (problem !== null) setUnsaved(lines => [...lines.filter(line => line.key !== key), { key, name: isTerminal(item) ? item.program : item.name }]); else setUnsaved([]); });
    },
    unsavedDismissal: () => unsaved()[0]?.name ?? null,
    retryDismissal: () => {
      void dismissals?.write([...dismissedKeys()]).then(problem => { if (problem === null) setUnsaved([]); });
    },
    clearUnsavedDismissal: () => setUnsaved(lines => lines.slice(1)),
    refresh: options => fetching(options?.terminals ? fetchAll : fetchTree),
    selected,
    terminalFocus,
    restored,
    collapsed,
    closedSections,
    setSectionOpen: (section, open) => { if (closedSections().has(section) === open) saveViewer({ sections: [...closedSections()].filter(each => each !== section).concat(open ? [] : [section]) }); },
    storageFailure,
    clearStorageFailure: () => setStorageFailure(null),
    toggleCollapsed: (id) => save({ selected: selected(), collapsed: [...setFlipped(flips => toggledFlips(flips, id, quiet())).keys()] }),
    select: (id, intent, focus = captureFocus(true)) => {
      select(id, focus, intent);
      const chosen = untrack(() => latest(() => model.tree.find(node => node.id === id && hasLiveTerminal(node))));
      const terminal = doorTerminalId(chosen);

      if (terminal !== null) state.placeTerminal?.(terminal);
    },
    shouldAcknowledgeAlerts: () => !restored() && (selectionIntent() === "open" || model.tree.some(node => node.id === selected() && node.kind === "agent")),
    nameOf: (actor) =>
      actor.kind === "user"
        ? "you"
        : actor.kind === "agent"
          ? (model.tree.find((node) => node.id === actor.id)?.name ?? actor.id)
          : actor.id,
    painted: () => painted,
    settled: async () => {
      await queue.onIdle();
      await new Promise<void>(resolve => createRoot(done => createEffect(() => fetchingNow() || pending().length > 0, busy => {
        if (busy) return;
        queueMicrotask(done);
        resolve();
      })));
    },
  };

  const renaming = createRenaming({ app, tree: () => model.tree, draw: state.draw, refresh: state.refresh, keepAsked: state.keepAsked });

  return state;
};


export const currentOwner = (rail: Pick<RailState, "nodes" | "exitOf">, actor: Actor | null | undefined) => {
  const node = actor?.kind === "agent" ? rail.nodes.find(node => node.id === actor.id) : undefined;

  return node ? { id: node.id, name: node.name, live: isDoor(node) && node.terminal_id !== null && rail.exitOf(node) === null } : undefined;
};
