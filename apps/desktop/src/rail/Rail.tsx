import { useTodoList } from "../todos/todoList";
import { FoldContent } from "../ui/FoldRow";
import { usePadList } from "../pads/padList";
import { createAgentPads } from "./pads/AgentPads";
import { createMove, MovePicker } from "./MovePicker";
import { EmptyRail } from "./EmptyRail";
import { failureOf } from "../app/failureOf";
import { captureFocus, provideFocusTarget, returnFocus } from "../keys/focus";
import { createNotes } from "./notes";
import * as v from "valibot";
import { copy } from "./copy";
import { ClearDoneIcon, createClearDone } from "./clearDone";
import { createEffect, createMemo, createRoot, createSignal, flush, For, onCleanup, Show, untrack } from "solid-js";
import { Dock } from "./Dock";
import { clearFailureOnClick } from "./clearFailureOnClick";
import { holdingPlace } from "../ui/holdPlace";
import { StatusNote } from "../ink/MountedLine";
import { SectionHead } from "../ink/SectionHead";
import { KindGlyph } from "../ink/KindGlyph";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { CHORDS, type ActionValue } from "../keys/chords";
import { captureActions, registerKeys } from "../keys/registry";
import { Sortable, type SortableMove } from "../ui/sortable";
import { keyMove, type DropRules, type RowKey, type TreeRow } from "../ui/treeDrop";
import { AppTree, tabStop, Trunks } from "../ui/TreeView";
import { TreeItem, TreeItemIndicator, createTreeController } from "@ui-sdk/solid/tree";
import { useConnectedProject } from "../state/connectedProject";
import { doorStateOf } from "./doorState";
import { knockerOf } from "../state/knock";
import { RailDialogs, type RailDialog } from "./dialogs";
import { RailConfirm } from "./menu/RailConfirm";
import { createRailMenu } from "./menu/model";
import { offered } from "./menu/entries";
import { isMode } from "./layout";
import { ExtensionRow } from "./ExtensionRow";
import { ancestorsOf, descendantsOf, isWorkstream, selectionAfterRemoval, siblingsOf } from "../state/railTopology";
import { RailRowView } from "./RailRow";
import { ownedCount } from "../changes/owned";
import { focusedRowId, keptMarks, keyedRowIdAt, ROW, rowIdAt, strandedRow, type RowActions } from "./rows";
import { strandedRowKeys } from "./strandedKeys";
import { SpawnPromptField } from "./SpawnPromptField";
import type { RailNode } from "@contracts/agent/RailNode";
import { contextMenu } from "../ui/contextMenu";
import { createRailDrag } from "./drag";
import { makeEventListener } from "@solid-primitives/event-listener";
import { RailToggle } from "./RailToggle";
import { createRailRegions } from "./railRegions";
import { bandOpen, createRailTree, laterBand, laterCount, sameList, sections, setBandOpen } from "./railTree";
import { snooze, snoozeEntry } from "./later";
import { settleEntries, settleOf } from "./settle";
import { copyEntries } from "./copyEntries";
import { createRowHistory } from "./rowHistory";
import { UndoLately } from "./UndoLately";
import { afterElseBefore } from "../keys/survivor";
import { RailFooter } from "./RailFooter";
import { createLaunch, railCommand } from "./railCommands";
import { moveTargets, projectTabDrop } from "./moveTargets";
import { hasConversation, isDoor } from "../state/doorNode";
import { createDraftField } from "../state/draftField";
import "./styles.css";

const taskSchema = v.object({ text: v.string(), parent: v.nullable(v.string()), model: v.null(), effort: v.null(), action: v.picklist(["note", "spawn"]) });

type Destination = Parameters<typeof createDraftField>[1];

const sameDestination = (a: Destination, b: Destination) => a.surface === b.surface && a.object === b.object && a.recipient === b.recipient;

const toggled = <T,>(set: ReadonlySet<T>, member: T): ReadonlySet<T> =>
  new Set(set.has(member) ? [...set].filter((each) => each !== member) : [...set, member]);

const ROW_KEYS = new Map<string, RowKey>([["ArrowUp", "up"], ["ArrowDown", "down"], ["ArrowRight", "in"], ["ArrowLeft", "out"]]);

const rowKeys = (element: HTMLElement, tree: () => DropRules & { rows: readonly TreeRow[] }, commit: (move: SortableMove) => void) => makeEventListener(element, "keydown", press => {
  const key = ROW_KEYS.get(press.key);

  if (!key || !press.altKey || press.ctrlKey || press.metaKey || press.shiftKey || !(press.target instanceof HTMLElement) || !press.target.matches(ROW)) return;
  press.stopPropagation();

  const id = press.target.dataset.id ?? "";
  const move = press.repeat || press.target.dataset.mode === "true" ? null : keyMove(tree(), id, key);

  if (!move) return;
  press.preventDefault();
  commit({ id, ...move });
}, { capture: true });

const trackFocus = (element: HTMLElement, report: (id: string | null) => void) => {
  makeEventListener(element, "focusin", press => report(press.target instanceof Element ? press.target.closest<HTMLElement>(ROW)?.dataset.id ?? null : null));
  makeEventListener(element, "focusout", press => { if (press.relatedTarget instanceof Node && !element.contains(press.relatedTarget)) report(null); });
};

const replacesSelection = (details: { reason: string; event?: Event | undefined }) => details.reason === "item-press" && details.event instanceof MouseEvent && !details.event.ctrlKey && !details.event.metaKey && !details.event.shiftKey;

const focusFirstRowUnlessMoved = (regions: () => readonly HTMLElement[]) => queueMicrotask(() => {
  const active = document.activeElement;

  if (active instanceof HTMLElement && active !== document.body && regions().some(region => region.contains(active)) && active.isConnected) return;
  regions().flatMap(region => [...region.querySelectorAll<HTMLElement>(ROW)])[0]?.focus();
});

const selectsAll = (details: { reason: string; event?: Event | undefined }) => details.reason === "list-navigation" && details.event instanceof KeyboardEvent && (details.event.metaKey || details.event.ctrlKey) && !details.event.shiftKey && !details.event.altKey && details.event.key.toLowerCase() === "a";

const rowsAfterChange = (next: string[], details: { reason: string; event?: Event | undefined }, current: string[], selectable: (id: string) => boolean): string[] => {
  const pressed = replacesSelection(details) ? next.find(id => !current.includes(id)) ?? current.find(id => !next.includes(id)) : undefined;
  const chosen = (pressed === undefined ? next : [pressed]).filter(selectable);

  return selectsAll(details) && chosen.every(id => current.includes(id)) ? [] : chosen;
};

const ctrlClickGuard = () => {
  let armed = false;

  const swallow = (event: Event) => {
    event.preventDefault();
    event.stopPropagation();
  };

  return {
    press: (event: PointerEvent) => {
      armed = event.button === 0 && event.ctrlKey;

      if (armed) swallow(event);
    },
    click: (event: MouseEvent) => {
      if (!armed && !event.ctrlKey) return;

      armed = false;
      swallow(event);
    },
    disarm: () => { armed = false; },
  };
};

const guardCtrlClick = (element: HTMLElement, settleItems: () => void) => {
  const ctrlClick = ctrlClickGuard();
  const disarm = () => { settleItems(); ctrlClick.disarm(); };

  makeEventListener(element, "keydown", disarm, { capture: true });
  makeEventListener(element, "pointerdown", ctrlClick.press, { capture: true });
  makeEventListener(element, "click", ctrlClick.click, { capture: true });
};

const watchRegion = (element: HTMLElement, settleItems: () => void, tree: () => DropRules & { rows: readonly TreeRow[] }, commit: (move: SortableMove) => void, report: (id: string | null) => void) => {
  guardCtrlClick(element, settleItems);
  rowKeys(element, tree, commit);
  trackFocus(element, report);
};

export const Rail = (props: { collapse?: () => void; peeked?: boolean; toggle?: { collapsed: boolean; onToggle: () => void } } = {}) => {
  const connected = useConnectedProject();
  const { app, project, rail, daemonExit } = connected;
  const otherProjects = moveTargets(connected.routing, { app, path: project.path, name: project.name, rail });

  const todoCount = createAgentPads();
  const [unfolded, setUnfolded] = createSignal<ReadonlySet<string | null>>(new Set());
  const failure = rail.commandFailure;

  createEffect(() => rail.failure() === null && rail.nodes.length > 0 ? new Set(rail.nodes.map(node => node.id)) : null, ids => {
    if (!ids) return;

    for (const draft of connected.drafts.list()) {
      const { surface, object } = draft.destination;

      if ((surface === "rail-name" || (surface === "rail-task" && object !== project.path && object !== "")) && !ids.has(object) && (draft.status === "draft" || draft.status === "failed")) void connected.drafts.discard(draft.revision);
    }
  });

  const startLabel = (node: RailNode) => rail.doorRetryable(node.id) ? copy.retryDoor : hasConversation(node) ? copy.resume : copy.startDoor;
  const [dialog, setDialog] = createSignal<RailDialog | null>(null);
  const { notes, tell, hold } = createNotes();
  const history = createRowHistory(connected.drafts.undo);

  const shownFailure = (id: string | undefined) => rail.nodes.find(node => node.id === id && node.kind === "agent" && node.status?.kind === "error" && !rail.dismissed(node));

  const moveAgent = createMove(connected, id => rowElement(id));
  const knownTodos = useTodoList(), knownPads = usePadList(), clearDone = createClearDone({ app, connected, rail, todos: () => knownTodos.all(), select: id => { setSelected([id]); rail.select(id); }, focusRow: id => focusRow(id), onFailure: (message, row) => failure.show(message, row, "rail", null, false, null) });

  const menu = createRailMenu({
    app, rail, onFailure: (message, item, details) => failure.show(message, item, "rail", null, false, details ?? null), acknowledge: failure.acknowledge, storage: connected.drafts, queue: connected.queue, phone: connected.phone,
    rename: id => { setEditingName(id); },
    extra: node => {
      const actions = actionsOf(node);

      return offered([
        ...settleEntries(app, rail, history, [node]).map(entry => entry.id === "settle" ? { ...entry, run: () => settleRows([node]) } : entry),
        ...snoozeRows([node]),
        ...copyEntries(connected, node, { copied: () => { failure.acknowledge(node.id); tell(node.id, copy.copied); }, fail: message => failure.show(message, node.id, "rail", null, false, null) }),
        { when: moveAgent.available(node.id), id: "move", label: copy.moveTo, shortcut: "M", run: () => moveAgent.open(node.id) },
        { when: node.kind === "agent" && node.can_make_workstream, id: "make-workstream", label: copy.makeWorkstream, run: () => { void menu.makeWorkstream(node); } },
        { when: node.kind === "agent" && node.can_save_as_mode, id: "save-as-mode", label: copy.saveAsMode, run: () => { setDialog({ kind: "save-as-mode", id: node.id }); } },
        { when: isMode(node), id: "mode-prompt", label: copy.modePromptMenu, run: () => { setDialog({ kind: "opening-prompt", id: node.id }); } },
        { when: node.kind === "workstream" && clearDone.offered(node.id), id: "clear-done", label: copy.clearDone, run: () => clearDone.request(node.id) }, { when: node.kind === "workstream", id: "share", label: copy.shareMenu, run: () => { setDialog({ kind: "share", id: node.id }); } },
        { id: "folder", label: copy.openFolder, run: actions.folder },
        { id: "editor", label: copy.openInEditor, run: actions.editor },
        { when: actions.kind === "workstream", id: "add", label: copy.addMenu, children: [
          { id: "add-todo", label: copy.todo, enabled: daemonExit() === null, run: () => connected.createIn("todo", node.id) },
          { id: "add-pad", label: copy.pad, enabled: daemonExit() === null, run: () => connected.createIn("pad", node.id) },
          { id: "add-terminal", label: copy.addTerminalMenu, enabled: daemonExit() === null, run: () => connected.createIn("terminal", node.id) },
        ] },
        { when: actions.kind === "workstream" && rail.exitOf(node) !== null && !connected.queue.entryOf(node.id), id: "start", label: startLabel(node), enabled: !rail.launching(node.id), run: () => { failure.clear(); rail.clearWorkstreamFailure(); void rail.startDoor(node.id); } },
      ]);
    },
    projects: otherProjects, machines: connected.machines.names, tell, hold,
    known: () => knownTodos.isLoaded() && !knownTodos.failure() && knownPads.loaded() && !knownPads.failure() ? { todos: knownTodos.all(), pads: knownPads.pads() } : null,
  });

  const [composing, setComposing] = createSignal(false);
  const [editingName, setEditingName] = createSignal<string | null>(null);
  const [taskDestination, setTaskDestination] = createSignal<string | null>(null);
  const task = () => connected.drafts.list().filter((entry) => entry.destination.surface === "rail-task").at(-1);

  const destinationName = (id: string) => id === "" || id === project.path ? copy.overview : rail.nodes.find((node) => node.id === id)?.name ?? copy.railDraftMissingTarget;

  const draft = () => {
    const text = task()?.value.text;

    return v.is(v.string(), text) ? text : "";
  };

  const taskParent = (saved = task()) => {
    if (!saved) return taskDestination();

    if (v.is(v.nullable(v.string()), saved.value.parent)) return saved.value.parent;

    return saved.destination.object === "" || saved.destination.object === project.path ? null : saved.destination.object;
  };

  const taskAction = (saved = task()) => {
    if (saved) return v.is(v.picklist(["note", "spawn"]), saved.value.action) ? saved.value.action : saved.destination.recipient === null ? "spawn" : "note";

    const original = rail.nodes.find((node) => node.id === taskDestination());

    return original !== undefined && doorStateOf(original, rail.exitOf(original), rail.launching(original.id), rail.doorFailure(original.id) !== null) === null ? "note" : "spawn";
  };

  const composeDestination = createMemo((): Destination => {
    const under = taskParent();

    return task()?.destination ?? { surface: "rail-task", object: under ?? project.path, recipient: taskAction() === "note" ? under : null };
  }, { equals: sameDestination });

  const compose = createMemo(() => {
    const destination = composeDestination();

    return untrack(() => createDraftField(connected.drafts, destination, taskSchema));
  });

  const keepDraft = (text: string, selection = task()?.selection ?? null) =>
    compose().keep({ text, parent: taskParent(), model: null, effort: null, action: taskAction() }, selection);

  let composeOpener: Element | null = null;

  const openCompose = (prompt?: ActionValue) => {
    captureFocus(true);

    if (!composing()) { composeOpener = document.activeElement; setTaskDestination(parent()); }

    setComposing(true);

    if (prompt !== undefined) keepDraft(String(prompt));
  };

  const { container, setContainer, modesMount, setModesMount, laterMount, setLaterMount, docks, regions } = createRailRegions();
  const { topology, sectionRows, rows, items, settleItems, branches, expanded, nodeRows, nodeIds, indexOf, treeRows, byKey, lifted, dropRules } = createRailTree(connected, unfolded, regions);

  const keepsMarks = createMemo(() => keptMarks(treeRows(), id => todoCount(id).total > 0 || ownedCount(connected.owned.read(id)) > 0));


  const isEmpty = () => rail.nodes.length === 0 && rail.failure() === null && rail.treeKnown();

  provideFocusTarget("rail.selected", () => untrack(container)?.closest(".rail")?.querySelector<HTMLElement>("[data-selected].rail-row"));
  const [field, setField] = createSignal<HTMLTextAreaElement>();

  const rowElement = (id: string) => regions().map(region => region.querySelector<HTMLElement>(`${ROW}[data-id="${CSS.escape(id)}"]`)).find(row => row !== null) ?? undefined;

  const [focused, setFocused] = createSignal<string | null>(null);
  let unmounted: string | null = null;

  createEffect(rows, current => untrack(() => {
    const id = unmounted ?? focused();

    unmounted = null;

    if (!id || document.activeElement !== document.body && !regions().some(region => region.contains(document.activeElement))) return;
    const visible = current.some(row => row.kind === "node" ? row.node.id === id : row.key === id);

    if (visible) return;
    const ancestors = id.startsWith("fold:") ? [id.slice(5).replace(/^internal:/, ""), ...ancestorsOf(topology(), id.slice(5).replace(/^internal:/, ""))] : ancestorsOf(topology(), id);
    const parent = ancestors.find(ancestor => current.some(row => row.kind === "node" && row.node.id === ancestor));

    if (!parent) {
      focusFirstRowUnlessMoved(regions);

      return;
    }

    const branch = id.startsWith("fold:") ? undefined : current.find(row => row.kind === "fold" && row.parent === parent &&
      row.group === (rail.nodes.find(node => node.id === id)?.visibility === "internal" ? "internal" : "idle"));

    const target = branch?.key ?? parent;
    setFocused(target);
    requestAnimationFrame(() => rowElement(target)?.focus());
  }));

  const openRow = (id: string) => {
    const knocking = rail.nodes.find(each => each.id === id && knockerOf(each) !== null);

    if (knocking) setDialog({ kind: "knock", id, name: knocking.name }); else { setSelected([id]); rail.select(id); }
  };

  const [selected, setSelected] = createSignal<string[]>(() => rail.selected() === null ? [] : [rail.selected()!]);
  const isSelected = (id: string) => selected().includes(id);

  const selectable = (value: string) => rail.nodes.some(node => node.id === value) && rowElement(value)?.closest("[hidden], [inert], [aria-disabled=true]") === null;

  const controller = createTreeController();

  const chooseRows = (next: string[], details: { reason: string; event?: Event | undefined }) => setSelected(rowsAfterChange(next, details, selected(), selectable));

  const applyExpanded = (expandedValue: string[]) => {
    const open = new Set(expandedValue);

    for (const id of branches()) {
      const section = [...sections, laterBand].find(section => `section:${section.id}` === id);

      if (section) setBandOpen(rail, section.id, open.has(id));
      else if (id.startsWith("fold:")) {
        const parent = id.slice(5);

        if (open.has(id) !== unfolded().has(parent)) setUnfolded(current => toggled(current, parent));
      }
      else if (open.has(id) === rail.collapsed().has(id)) rail.toggleCollapsed(id);
    }
  };

  const focusRow = (id: string) => controller.focus(id);

  // Called before the rows leave; the result moves focus once they have.
  const focusAfterLeave = (nodes: readonly RailNode[]) => {
    const ids = new Set(nodes.map(node => node.id));
    const initialHeld = focused();
    const next = initialHeld !== null && ids.has(initialHeld) ? afterElseBefore(nodeIds(), initialHeld, id => !ids.has(id) && !ancestorsOf(topology(), id).some(each => ids.has(each))) : undefined;

    return () => {
      flush();

      if (next !== undefined && !nodeIds().includes(initialHeld!)) requestAnimationFrame(() => focusRow(next));
    };
  };

  const settleRows = (nodes: readonly RailNode[]) => {
    const land = focusAfterLeave(nodes);

    void settleOf(app, rail, history, nodes).run();
    land();
  };

  const snoozeAt = (nodes: readonly RailNode[]) => (until: number | null) => {
    const land = focusAfterLeave(nodes);

    void snooze(app, rail, history, nodes, until);
    land();
  };

  const snoozeRows = (nodes: readonly RailNode[]) => snoozeEntry(rail, nodes, Date.now(), snoozeAt(nodes));

  const selectedNodes = () => nodeRows().flatMap(row => isSelected(row.node.id) ? [row.node] : []);

  const removeSelection = (chosen = selectedNodes()) => {
    const after = selectionAfterRemoval(rail.nodes.map(node => ({ ...node })), nodeIds(), rail.selected(), chosen);
    void menu.requestRemoveSelection(chosen, () => {
      void rail.refresh().then(() => {
        const survivors = new Set(nodeIds());
        const next = after(id => survivors.has(id));
        setSelected(next ? [next] : []);
        rail.select(next ?? null);

        if (next) focusRow(next);
        else container()?.focus();
      });
    });
  };

  const openSelectionMenu = (node: RailNode, x: number, y: number) => {
    const outside = !isSelected(node.id);

    if (outside) setSelected([node.id]);

    focusRow(node.id);
    const chosen = outside ? [node] : selectedNodes();

    if (chosen.length < 2) return menu.open(node, rail.exitOf(node), x, y);

    return contextMenu(app, [
      { id: "group", label: copy.group, run: async () => {
        const ids = chosen.map(each => each.id);
        const added = rail.adding();
        const outcome = await railCommand(rail, { item: node.id, draw: () => rail.drawGroup(ids, copy.newWorkstreamTitle), call: () => app.rpc("rail.group", { ids }) });

        if (outcome.kind !== "applied") return;
        const group = outcome.value;

        if (rail.collapsed().has(group.id)) rail.toggleCollapsed(group.id);
        added(group.id);
        setSelected([group.id]);
        setEditingName(group.id);
      } },
      ...settleEntries(app, rail, history, chosen), ...snoozeRows(chosen), { id: "remove-selection", label: copy.removeAll, shortcut: "⇧⌘⌫", run: () => removeSelection(chosen) },
    ], x, y);
  };

  const tabbableId = createMemo(() => {
    const selected = rail.selected();
    const ids = nodeIds();

    return ids.find((id) => id === selected) ?? ids[0] ?? null;
  });

  const removeSelected = (repeat: boolean) => {
    if (!repeat && selectedNodes().length > 1) {
      removeSelection();

      return;
    }

    const id = selectedNodes()[0]?.id ?? rail.selected();
    const node = rail.nodes.find((candidate) => candidate.id === id);
    const row = id === null ? undefined : rowElement(id);

    if (repeat || !node || !row) return;

    const ids = nodeIds();
    const open = rail.selected();
    const next = selectionAfterRemoval(rail.nodes, ids, open, [node])(each => each !== node.id);
    const go = (id: string) => { setSelected([id]); rail.select(id); focusRow(id); };

    menu.requestRemove(node, rail.exitOf(node), () => untrack(() => {
      if (next === undefined || rail.selected() !== node.id && !isSelected(node.id)) return;

      go(next);

      return () => untrack(() => { if (next !== open && rail.selected() === next) go(node.id); });
    }));
  };

  const openMenuAtFocusedRow = (press: KeyboardEvent) => {
    const id = focusedRowId(press);
    const row = id === undefined ? undefined : rowElement(id);
    const node = rail.nodes.find((candidate) => candidate.id === id);

    if (row && node) {
      const box = row.getBoundingClientRect();
      void openSelectionMenu(node, box.left, box.bottom);
    }
  };

  const { railStep, pointerOutside } = createRailDrag(rail, container, docks, openRow);

  const trueIndex = (id: string, parent: string | null, shown: number): number => {
    if (shown === 0) return 0;

    const anchor = treeRows().filter((row) => row.parent === parent && row.id !== id)[shown - 1];

    return anchor === undefined ? shown : siblingsOf(topology(), parent).filter((node) => node.id !== id).findIndex((node) => node.id === anchor.id) + 1;
  };

  const moveTo = ({ id, parent, index }: SortableMove) => {
    if (daemonExit() !== null || pointerOutside()) return;

    return moveAgent.move({ id, parent, index: trueIndex(id, parent, index) });
  };


  const parent = (): string | null => {
    const selected = rail.nodes.find((node) => node.id === rail.selected());

    return selected?.kind === "workstream" ? selected.id : null;
  };

  const launch = createLaunch(rail);

  const spawn = (prompt: string | null, machine = "") => ({
    draw: () => rail.drawNew("agent", copy.newAgent, null, true),
    call: async () => (await launch(size => app.rpc("agent.spawn", { cwd: project.path, prompt, parent: null, model: null, effort: null, ...machine && { machine }, ...size }))).id,
  });

  const spawnAgent = (machine: string) => {
    if (!canSpawn()) return;
    const added = rail.adding();

    void railCommand(rail, { ...spawn(null, machine), label: copy.newAgent, retry: () => spawnAgent(machine) }).then(outcome => {
      if (outcome.kind === "applied") added(outcome.value);
    });
  };

  const startAgent = (machine: string) => composing() ? field()?.focus() : spawnAgent(machine);

  const createWorkstream = () => void rail.createWorkstream();

  const directoryOf = (node: RailNode) => (isDoor(node) ? node.worktree?.path : undefined) ?? project.path;

  const opened = async (open: () => Promise<void>) => {
    const failed = await failureOf(open);

    if (failed !== null) failure.show(failed);
  };

  const rowIcons = (node: RailNode): Pick<RowActions, "folder" | "editor" | "menu"> => ({
    menu: click => {
      if (!(click.currentTarget instanceof HTMLElement)) return;
      const box = click.currentTarget.getBoundingClientRect();
      void menu.open(node, rail.exitOf(node), box.left, box.bottom);
    },
    folder: () => void opened(() => app.openTarget({ kind: "path", path: directoryOf(node), line: null })),
    editor: () => void opened(() => app.openInEditor(directoryOf(node))),
  });

  const agentActions = (node: RailNode, base: Pick<RowActions, "folder" | "editor" | "menu">) => {
    const exit = rail.exitOf(node);
    const actions: Extract<RowActions, { kind: "agent" }> = { ...base, kind: "agent" };

    if (isMode(node)) actions.restart = {
      pending: menu.restartPending(node.id),
      run: () => { menu.restartRow(node.id); },
    };

    if (menu.isRunning(node, exit)) Object.assign(actions, { stop: () => menu.requestStop(node, exit), ci: node.kind === "agent" && node.place !== undefined });
    else if (isMode(node) ? hasConversation(node) : isDoor(node) && node.can_resume) actions.play = () => (isMode(node) ? menu.playRow(node.id) : menu.requestRestart(node, exit));

    return actions;
  };

  const actionsOf = (node: RailNode): RowActions => {
    const base = rowIcons(node);

    switch (node.kind) {
      case "workstream": return menu.isRunning(node, rail.exitOf(node)) && node.attempt !== null ? { ...base, kind: "workstream", stop: () => menu.requestStop(node, rail.exitOf(node)) } : { ...base, kind: "workstream" };
      case "group": case "extension": return { ...base, kind: "group" };
      case "agent": return agentActions(node, base);
    }
  };

  const [asking, setAsking] = createSignal(false);

  const deliver = async (sent: { revision: string; destination: Destination }, prompt: string | null, door: string | null) => {
    const added = rail.adding();

    const retry = () => {
      const saved = connected.drafts.list().find(entry => entry.revision === sent.revision);

      if (!saved || !canSpawn() || saved.status === "unknown") return;

      void submitPrompt(prompt, saved);
    };

    const slow = setTimeout(() => setAsking(true), 500);

    const send = async (call: () => ReturnType<typeof railCommand<string | null>>) => {
      const { field, dispose } = createRoot(dispose => ({ field: createDraftField(connected.drafts, sent.destination, taskSchema, sent), dispose }));

      field.save();

      try { return await field.send(call); } finally { dispose(); }
    };

    try {
      const outcome = await send(() => door === null
        ? railCommand(rail, { ...spawn(prompt), label: copy.newAgent, retry })
        : railCommand(rail, { call: () => app.rpc("message.send", { to: door, kind: "note", body: prompt ?? "", replyTo: null }).then(() => null), label: copy.newAgent, retry }));

      const latest = task();

      if (outcome.kind !== "applied" || latest?.status === "draft" && sameDestination(latest.destination, sent.destination)) return;

      if (outcome.result !== null) added(outcome.result);
      setComposing(false);
    } finally {
      clearTimeout(slow);
      setAsking(false);
    }
  };

  const submitPrompt = async (prompt: string | null, saved?: NonNullable<ReturnType<typeof task>>) => {
    if (!saved && !task()) { keepDraft(draft()); flush(); }

    const snapshot = saved ?? task();

    if (!snapshot || snapshot.status === "pending" || snapshot.status === "unknown") return;
    const under = taskParent(snapshot);

    if (under !== null && !rail.nodes.some((node) => node.id === under && node.kind === "workstream")) {
      failure.show(copy.railDraftUnavailable);

      return;
    }

    await deliver(snapshot, prompt, prompt !== null && taskAction(snapshot) === "note" ? snapshot.destination.recipient ?? under : null);
  };

  const canSpawn = () => !rail.workstreamCreating() && !rail.doorPending(rail.selected() ?? "") && daemonExit() === null;

  clearFailureOnClick(rail);

  const settles = (id: string | null | undefined) => rail.nodes.find(node => node.id === id && settleOf(app, rail, history, [node]).offered());

  registerKeys({ kind: "app" }, [
    { action: CHORDS["rail.move"], when: press => moveAgent.available(keyedRowIdAt(press, rail.selected())), capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return { available: () => !!id && !!focus?.isConnected && moveAgent.available(id), invoke: () => { if (id) moveAgent.open(id); } };
    } },
    { action: CHORDS["rail.settle"], when: press => settles(keyedRowIdAt(press, rail.selected())) !== undefined, capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return { available: () => !!focus?.isConnected && daemonExit() === null && settles(id) !== undefined, invoke: () => {
        const node = settles(id);

        if (node) settleRows(selectedNodes().length > 1 && isSelected(node.id) ? selectedNodes() : [node]);
      } };
    } },
    { action: CHORDS["agent.restart-mode"], when: press => rail.nodes.some(node => node.id === keyedRowIdAt(press, rail.selected()) && isMode(node)), capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return {
        available: () => !!id && !!focus?.isConnected && daemonExit() === null && rail.nodes.some(node => node.id === id && isMode(node)),
        invoke: () => { if (id) menu.restartRow(id); },
      };
    } },
    { action: CHORDS["agent.new"], match: "key", capture: () => ({ available: () => composing() || canSpawn(), invoke: () => {
      startAgent("");
    } }) },
    { action: untrack(() => ({ ...CHORDS["agent.new-with-prompt"], get what() { return isEmpty() ? copy.newWorkstreamTitle : copy.newAgentWithAPrompt; } })), match: "key", capture: () => ({ available: canSpawn, invoke: args => { if (isEmpty()) createWorkstream(); else openCompose(args?.prompt); } }) },
    { action: CHORDS["workstream.new"], capture: () => ({ available: canSpawn, invoke: createWorkstream }) },
    { action: CHORDS["mode.new"], capture: () => ({ available: canSpawn, invoke: () => setDialog({ kind: "create-mode" }) }) },
    { chords: ["ContextMenu", "Shift+F10"], when: (press) => focusedRowId(press) !== undefined, run: openMenuAtFocusedRow },
    { chords: ["Escape"], when: press => shownFailure(focusedRowId(press)) !== undefined, run: press => rail.dismiss(shownFailure(focusedRowId(press))!) },
    { action: CHORDS["rail.remove"], capture: () => ({ available: () => (selectedNodes().length > 0 || rail.nodes.some((node) => node.id === rail.selected())) && daemonExit() === null, invoke: () => removeSelected(false) }) },
  ]);

  const rename = (when?: (press: KeyboardEvent) => boolean) => ({ action: CHORDS["rail.rename"], ...when && { when }, capture: (focus: Element | null) => {
    const id = rowIdAt(focus, rail.selected());

    return { available: () => !!id && !!focus?.isConnected && !focus?.closest("[data-dnd-dragging]") && daemonExit() === null && editingName() === null && rail.nodes.some(node => node.id === id), invoke: () => { if (id) setEditingName(id); } };
  } });

  for (const element of [container, modesMount, laterMount]) registerKeys({ kind: "region", element }, [rename()]);
  registerKeys({ kind: "app" }, [rename(strandedRow), ...strandedRowKeys({ nodes: () => rail.nodes, ids: nodeIds, selected: rail.selected, collapsed: rail.collapsed, active: () => daemonExit() === null, toggle: rail.toggleCollapsed, go: next => { setSelected([next]); rail.select(next); focusRow(next); } })]);

  createEffect(
    rail.selected,
    (id) => {
      if (id === null || untrack(rail.restored)) return;

      queueMicrotask(() => rowElement(id)?.scrollIntoView({ block: "nearest" }));
    },
  );

  createEffect(regions, elements => elements.forEach(element => watchRegion(element, settleItems, () => ({ rows: treeRows(), ...dropRules }), moveTo, setFocused)));

  const holdScroll = holdingPlace();

  const undoLatest = () => {
    const ids = history.latest()?.ids ?? [];

    void connected.drafts.undo.undo("rail").then(() => {
      flush();

      if (ids[0] !== undefined) focusRow(ids[0]);
    });
  };

  const undoLately = (at: string) => <Show when={history.latest()?.at === at}><UndoLately undo={undoLatest} /></Show>;

  return (
    <>
    <MovePicker replacement={rowElement} target={moveAgent.target()} destinations={moveAgent.destinations()} close={moveAgent.close} choose={(id, parent) => { void moveAgent.move({ id, parent, index: siblingsOf(topology(), parent).length }); }} />
    <Show when={isEmpty()}><EmptyRail onNew={() => captureActions(document.activeElement).find(action => action.value === "action:chord:⌘N")?.run()} onWorkstream={() => captureActions(document.activeElement).find(action => action.value === "action:chord:⇧⌘N")?.run()} available={canSpawn()} /></Show>
    <div class="rail-scroll" ref={holdScroll}>
    <div class="rail-tree" data-history-region="rail" tabindex="-1" ref={setContainer}>
      <Show when={composing()}>
        <StatusNote text={task() && taskParent() !== parent() ? (copy.railDraftTaskTarget(taskParent() === null ? project.name : destinationName(taskParent()!))) : null} />
        <SpawnPromptField
          ref={setField}
          value={draft()}
          selection={task()?.selection ?? null}
          onSelection={(selection) => { if (task()?.status === "draft") keepDraft(draft(), selection); }}
          onInput={keepDraft}
          onSubmit={(prompt) => { if (canSpawn()) submitPrompt(prompt); }}
          onCancel={() => { setComposing(false); returnFocus(composeOpener); }}
        />
      </Show>
      <Sortable.Root
        class="rail-sortable" ids={nodeIds()} docks={docks()} external={projectTabDrop(otherProjects, id => rail.nodes.find(node => node.id === id))}
        tree={{
          rows: treeRows(),
          indent: railStep(),
          bounds: () => container()?.getBoundingClientRect(),
          inset: (element) => {
            const content = element.querySelector<HTMLElement>(".line");

            return content ? content.getBoundingClientRect().left - element.getBoundingClientRect().left : 0;
          },
          ...dropRules,
          onMove: moveTo,
          accepts: () => !pointerOutside(),
        }}
      >
      <Show when={props.toggle && sectionRows().some(each => each.id === "workstreams") ? props.toggle : undefined}>{toggle => <RailToggle collapsed={toggle().collapsed} onToggle={toggle().onToggle} />}</Show>
      <AppTree<"multiple"> aria-label={copy.rail} aria-disabled={daemonExit() !== null ? "true" : undefined}
        items={items()} mode="multiple" expandOnPress={false} controller={controller}
        expanded={expanded()} onExpandedChange={applyExpanded}
        value={selected()} onValueChange={chooseRows}
      >
        <For each={[...sections, laterBand]}>{section => <Show when={sectionRows().find(each => each.id === section.id)}>
          <Dock mount={section.id === "later" ? laterMount() : section.id === "modes" ? modesMount() : undefined}>
          <div class={section.id === "later" ? "rail-section rail-later" : "rail-section"} role="group" aria-label={section.label}>
            <SectionHead icon={section.icon} label={section.label} count={section.id === "later" ? laterCount(topology()) : undefined} disclosure={{ value: `section:${section.id}`, open: bandOpen(rail, section.id), setOpen: open => setBandOpen(rail, section.id, open) }} action={section.id === "later" ? undoLately("later") : undefined} />
        <div class="rail-section-rows" data-scroll={section.id === "modes" ? "" : undefined}>
        <For each={sectionRows().find(each => each.id === section.id)?.rows.map(row => row.key) ?? []}>
          {(key) => (
            <Show when={byKey().get(key)}>
              {(row) => {
                const node = createMemo(() => {
                  const current = row();

                  return current.kind === "node" ? current : undefined;
                });

                const fold = createMemo(() => {
                  const current = row();

                  return current.kind === "fold" ? current : undefined;
                });

                return (
                  <>
                    <Show when={node()}>
                      {(view) => {
                        const id = untrack(() => view().node.id);
                        onCleanup(() => { if (document.activeElement?.closest<HTMLElement>(ROW)?.dataset.id === id) unmounted = id; });
                        const below = createMemo(() => topology(), { equals: (a, b) => sameList(descendantsOf(a, id), descendantsOf(b, id)) });

                        return (
                        <Sortable.Item id={view().node.id} index={indexOf().get(view().node.id) ?? 0} disabled={daemonExit() !== null} fixed={isMode(view().node) || view().node.kind === "extension"}>{(parts) =>
                        <Show when={view().node.kind === "extension"} fallback={<RailRowView
                          row={view()}
                          topology={below()}
                          todos={todoCount(view().node.id)} marks={keepsMarks()(view().node.id)} selected={isSelected(view().node.id)}
                          actions={actionsOf(view().node)} note={notes().get(view().node.id)}
                          doorAction={<Show when={isWorkstream(view().node) && rail.exitOf(view().node) !== null && !connected.queue.entryOf(view().node.id)}><IconButton aria-label={startLabel(view().node)} aria-disabled={rail.launching(view().node.id) ? "true" : "false"} onKeyDown={event => event.stopPropagation()} onClick={event => { event.stopPropagation(); failure.clear(); rail.clearWorkstreamFailure(); void rail.startDoor(view().node.id); }}><Icon name="play" /></IconButton></Show>} clearing={[clearDone.open(), clearDone.slow()].includes(view().node.id)} clearAction={<Show when={isWorkstream(view().node) && clearDone.offered(view().node.id)}><ClearDoneIcon node={view().node} clear={clearDone} /></Show>}
                          rootDivider={view().depth === 0 && branches().has(view().node.id) && view().key !== sectionRows().find(each => each.id === section.id)?.rows[0]?.key}
                          editing={editingName() === view().node.id}
                          multiple={selected().length > 1}
                          tabbable={tabbableId() === view().node.id}
                          branch={branches().has(view().node.id)}
                          onToggle={() => rail.toggleCollapsed(view().node.id)} onRetryRemoval={() => menu.requestRemove(view().node, rail.exitOf(view().node))}
                          onOpen={id => openRow(id ?? view().node.id)}
                          onFailure={(message) => {
                            const id = view().node.id;
                            failure.show(message, id, "rail", () => setEditingName(id));
                          }}
                          onEditing={(editing) => setEditingName(editing ? view().node.id : null)}
                          onRename={(name) => {
                            const id = view().node.id;

                            return rail.rename(id, name).then(() => { failure.acknowledge(id); });
                          }}
                          lifted={parts.isDragging()} folded={lifted() === view().node.id}
                          sortRef={parts.ref}
                          onOpenMenu={(x, y) => void openSelectionMenu(view().node, x, y)} onSettle={() => settleRows([view().node])}
                        />}><ExtensionRow row={view()} tabbable={tabbableId() === view().node.id} onOpen={() => openRow(view().node.id)} onOpenMenu={(x, y) => void openSelectionMenu(view().node, x, y)} sortRef={parts.ref} /></Show>
                        }</Sortable.Item>
                        );
                      }}
                    </Show>
                    <Show when={fold()}>
                      {(view) => (
                        <TreeItem value={view().key} class="rail-fold row-wash row-wash-inert" data-id={view().key} aria-label={copy.foldLabel(view())} data-undo={history.latest()?.at === view().key.slice(5) ? "" : undefined}
                          style={{ "--indent": `calc(${view().depth} * var(--rail-step) + var(--rail-inset))` }}
                          onClick={click => { if (!click.defaultPrevented) setUnfolded(open => toggled(open, view().key.slice(5))); }}
                          render={tabStop(() => false)}>
                          <Trunks depth={view().depth} trail={view().trail} stem={view().open} />
                          <FoldContent label={copy.foldLabel(view())} glyph={<KindGlyph kind={view().status} decorative />} />
                          <TreeItemIndicator><Icon name="right" /></TreeItemIndicator>
                          {undoLately(untrack(() => view().key.slice(5)))}
                        </TreeItem>
                      )}
                    </Show>
                  </>
                );
              }}
            </Show>
          )}
        </For>
        </div>
          </div>
          </Dock>
        </Show>}</For>
      </AppTree>
      </Sortable.Root>
    </div>
    </div>

      <RailDialogs dialog={dialog} close={() => setDialog(null)} menu={menu} rowElement={rowElement} />
      <RailConfirm menu={menu} rowElement={rowElement} />
      <RailFooter modesMount={setModesMount} modes={sectionRows().some(each => each.id === "modes")} laterMount={setLaterMount} later={sectionRows().some(each => each.id === "later")} asking={asking} canSpawn={canSpawn} startAgent={startAgent} createWorkstream={createWorkstream} openCreateMode={() => setDialog({ kind: "create-mode" })} openAdopt={() => setDialog({ kind: "adopt-worktree" })} openShareLink={() => setDialog({ kind: "open-share-link" })} />
    </>
  );
};
