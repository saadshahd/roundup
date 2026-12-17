import { useTodoList } from "../todos/todoList";
import { FoldContent } from "../ui/FoldRow";
import { usePadList } from "../pads/padList";
import { createAgentPads } from "./pads/AgentPads";
import { createMove, MovePicker } from "./MovePicker";
import { createSnooze, SnoozePicker } from "./SnoozePicker";
import { snoozeItem } from "./snooze";
import { EmptyRail } from "./EmptyRail";
import { failureOf } from "../app/failureOf";
import { captureFocus, provideFocusTarget, returnFocus } from "../keys/focus";
import { type createCopyFeedback } from "../ui/CopyButton";
import * as v from "valibot";
import { copy } from "./copy";
import { createEffect, createMemo, createRoot, createSignal, flush, For, onCleanup, Show, untrack } from "solid-js";
import { Portal, type JSX } from "@solidjs/web";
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
import { knockerOf } from "../share/knock";
import { RailDialogs, type RailDialog } from "./dialogs";
import { RailConfirm } from "./menu/RailConfirm";
import { createRailMenu } from "./menu/model";
import { offered } from "./menu/entries";
import { isMode } from "./layout";
import { ExtensionRow } from "./ExtensionRow";
import { ancestorsOf, descendantsOf, isWorkstream, siblingsOf } from "../state/railTopology";
import { RailRowView } from "./RailRow";
import { ownedCount } from "../changes/owned";
import { focusedRowId, keptMarks, keyedRowIdAt, ROW, rowIdAt, strandedRow, type RowActions } from "./rows";
import { strandedRowKeys } from "./strandedKeys";
import { SpawnPromptField } from "./SpawnPromptField";
import type { RailNode } from "@contracts/agent/RailNode";
import { contextMenu } from "../ui/contextMenu";
import { draftsOf } from "../state/railStorage";
import { createRailDrag } from "./drag";
import { makeEventListener } from "@solid-primitives/event-listener";
import { afterElseBefore } from "../keys/survivor";
import { RailToggle } from "./RailToggle";
import { bandOpen, createRailTree, laterBand, laterCount, sameList, sections, setBandOpen } from "./railTree";
import { laterEntry } from "./later";
import { RailFooter } from "./RailFooter";
import { StartMachine } from "./StartMachine";
import { createLaunch, railCommand } from "./railCommands";
import { moveTargets, projectTabDrop } from "./moveTargets";
import { markDoneOf } from "./attention";
import { hasConversation, isDoor } from "../state/doorNode";
import { createDraftField } from "../state/draftField";
import "./styles.css";

const taskSchema = v.object({ text: v.string(), parent: v.nullable(v.string()), model: v.null(), effort: v.null(), action: v.picklist(["note", "spawn"]) });

type Destination = Parameters<typeof createDraftField>[1];

const sameDestination = (a: Destination, b: Destination) => a.surface === b.surface && a.object === b.object && a.recipient === b.recipient;

const toggled = <T,>(set: ReadonlySet<T>, member: T): ReadonlySet<T> =>
  new Set(set.has(member) ? [...set].filter((each) => each !== member) : [...set, member]);

const ROW_KEYS = new Map<string, RowKey>([["ArrowUp", "up"], ["ArrowDown", "down"], ["ArrowRight", "in"], ["ArrowLeft", "out"]]);

// U41, U7276c: `⌥` with an arrow on a focused row moves it one call, and a chord with no move leaves the press as it was; ui-sdk's tree would take Alt+←/→ as collapse or expand of everything below it, so no press of these reaches it.
const rowKeys = (element: HTMLElement, tree: () => DropRules & { rows: readonly TreeRow[] }, commit: (move: SortableMove) => void) => makeEventListener(element, "keydown", press => {
  const key = ROW_KEYS.get(press.key);

  if (!key || !press.altKey || press.ctrlKey || press.metaKey || press.shiftKey || !(press.target instanceof HTMLElement) || !press.target.matches(ROW)) return;
  press.stopPropagation();

  const id = press.target.dataset.id ?? "";
  // A Mode row stays put, as under a pointer; a row the tree lacks has no move.
  const move = press.repeat || press.target.dataset.mode === "true" ? null : keyMove(tree(), id, key);

  if (!move) return;
  press.preventDefault();
  commit({ id, ...move });
}, { capture: true });

// U5531b, U5991a: reports the row inside `element` that holds focus, so one that leaves hands its focus to the nearest row left. ui-sdk's tree reports only the keyboard's moves, and a press or a `focus()` call moves focus too.
const trackFocus = (element: HTMLElement, report: (id: string | null) => void) => {
  makeEventListener(element, "focusin", press => report(press.target instanceof Element ? press.target.closest<HTMLElement>(ROW)?.dataset.id ?? null : null));
  makeEventListener(element, "focusout", press => { if (press.relatedTarget instanceof Node && !element.contains(press.relatedTarget)) report(null); });
};

/** Whether the tree's change came from a plain press of a row, with no modifier key down: the press that replaces the selection. */
const replacesSelection = (details: { reason: string; event?: Event | undefined }) => details.reason === "item-press" && details.event instanceof MouseEvent && !details.event.ctrlKey && !details.event.metaKey && !details.event.shiftKey;

/** Once the next microtask runs, focus goes to the first row in `tree`, unless it already moved to a row there that survived (a removal's own advance). */
const focusFirstRowUnlessMoved = (tree: () => HTMLElement | undefined) => queueMicrotask(() => {
  const active = document.activeElement;

  if (active instanceof HTMLElement && active !== document.body && tree()?.contains(active) && active.isConnected) return;
  tree()?.querySelector<HTMLElement>(ROW)?.focus();
});

/** Whether the tree's change is its select-all: ⌘A, or Ctrl+A, with no other modifier. */
const selectsAll = (details: { reason: string; event?: Event | undefined }) => details.reason === "list-navigation" && details.event instanceof KeyboardEvent && (details.event.metaKey || details.event.ctrlKey) && !details.event.shiftKey && !details.event.altKey && details.event.key.toLowerCase() === "a";

/**
 * The rows a tree change leaves selected: a plain press replaces them with the row it pressed. The tree's select-all counts
 * section and fold branches, which no selection holds, so it never finds everything chosen; with every chosen row already
 * selected, select-all clears instead.
 */
const rowsAfterChange = (next: string[], details: { reason: string; event?: Event | undefined }, current: string[], selectable: (id: string) => boolean): string[] => {
  const pressed = replacesSelection(details) ? next.find(id => !current.includes(id)) ?? current.find(id => !next.includes(id)) : undefined;
  const chosen = (pressed === undefined ? next : [pressed]).filter(selectable);

  return selectsAll(details) && chosen.every(id => current.includes(id)) ? [] : chosen;
};

/** macOS Ctrl-click opens the menu: its press and its compatibility click, which may come without ctrlKey, must not focus, toggle or open a row. */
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
    // A native menu may consume the compatibility click; the next key activates as usual.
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

export const Rail = (props: { collapse?: () => void; peeked?: boolean; toggle?: { collapsed: boolean; onToggle: () => void } } = {}) => {
  const connected = useConnectedProject();
  const { app, project, rail, daemonExit } = connected;
  const otherProjects = moveTargets(connected.routing, { app, path: project.path, name: project.name, rail });

  const todoCount = createAgentPads();
  const [unfolded, setUnfolded] = createSignal<ReadonlySet<string | null>>(new Set());
  const failure = rail.commandFailure;
  const retained = draftsOf(connected.drafts);

  // U7978c: a name or task draft of an Agent or Workstream that is gone has no field to show it.
  createEffect(() => rail.failure() === null && rail.nodes.length > 0 ? new Set(rail.nodes.map(node => node.id)) : null, ids => {
    if (!ids) return;

    for (const draft of retained.records()) {
      const { surface, object } = draft.destination;

      if ((surface === "rail-name" || (surface === "rail-task" && object !== project.path && object !== "")) && !ids.has(object) && (draft.status === "draft" || draft.status === "failed")) retained.discard(draft.revision);
    }
  });

  const [dialog, setDialog] = createSignal<RailDialog | null>(null);
  const copied = new Map<string, ReturnType<typeof createCopyFeedback>>();

  const shownFailure = (id: string | undefined) => rail.nodes.find(node => node.id === id && node.kind === "agent" && node.status?.kind === "error" && !rail.dismissed(node));

  const moveAgent = createMove(connected, id => rowElement(id)); const snoozer = createSnooze(connected, (message, id) => failure.show(message, id, "rail", null, false, null), id => rowElement(id));
  const knownTodos = useTodoList(), knownPads = usePadList();

  const menu = createRailMenu({
    app, rail, onFailure: (message, item, details) => failure.show(message, item, "rail", null, false, details ?? null), acknowledge: failure.acknowledge, storage: connected.drafts, queue: connected.queue, phone: connected.phone,
    rename: id => { setEditingName(id); },
    extra: node => {
      const actions = actionsOf(node);

      return offered([
        { when: node.kind === "agent" && node.status?.kind === "error" && !rail.dismissed(node), id: "dismiss", label: copy.dismissError, run: () => { rail.dismiss(node); } },
        { when: markDoneOf(rail, node).offered(), id: "mark-done", label: copy.markDone, run: markDoneOf(rail, node).run },
        { when: moveAgent.available(node.id), id: "move", label: copy.moveTo, shortcut: "M", run: () => moveAgent.open(node.id) }, snoozeItem(snoozer, node), ...laterEntry(app, rail, [node]),
        { when: node.kind === "agent" && node.can_make_workstream, id: "make-workstream", label: copy.makeWorkstream, run: () => { void menu.makeWorkstream(node); } },
        { when: node.kind === "agent" && node.can_save_as_mode, id: "save-as-mode", label: copy.saveAsMode, run: () => { setDialog({ kind: "save-as-mode", id: node.id }); } },
        { when: isMode(node), id: "mode-prompt", label: copy.modePromptMenu, run: () => { setDialog({ kind: "opening-prompt", id: node.id }); } },
        { when: node.kind === "workstream", id: "share", label: copy.shareMenu, run: () => { setDialog({ kind: "share", id: node.id }); } },
        { id: "folder", label: copy.openFolder, run: actions.folder },
        { id: "editor", label: copy.openInEditor, run: actions.editor },
        { when: actions.kind === "workstream", id: "add", label: copy.addMenu, children: [
          { id: "add-todo", label: copy.todo, enabled: daemonExit() === null, run: () => connected.createIn("todo", node.id) },
          { id: "add-pad", label: copy.pad, enabled: daemonExit() === null, run: () => connected.createIn("pad", node.id) },
          { id: "add-terminal", label: copy.addTerminalMenu, enabled: daemonExit() === null, run: () => connected.createIn("terminal", node.id) },
        ] },
        { when: actions.kind === "workstream" && rail.exitOf(node) !== null && !connected.queue.entryOf(node.id), id: "start", label: rail.doorRetryable(node.id) ? copy.retryDoor : copy.startDoor, enabled: !rail.launching(node.id), run: () => { failure.clear(); rail.clearWorkstreamFailure(); void rail.startDoor(node.id); } },
      ]);
    },
    feedback: id => copied.get(id), projects: otherProjects,
    known: () => knownTodos.isLoaded() && !knownTodos.failure() && knownPads.loaded() && !knownPads.failure() ? { todos: knownTodos.all(), pads: knownPads.pads() } : null,
  });

  /** Gates `⌘N` in the chord handler and the add-agent click below, so an open field is never dropped mid-type (U33). */
  const [composing, setComposing] = createSignal(false);
  const [editingName, setEditingName] = createSignal<string | null>(null);
  const [taskDestination, setTaskDestination] = createSignal<string | null>(null);
  const task = () => retained.records().filter((entry) => entry.destination.surface === "rail-task").at(-1);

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

  const { topology, sectionRows, rows, items, settleItems, branches, expanded, nodeRows, nodeIds, indexOf, treeRows, byKey, lifted, dropRules } = createRailTree(connected, unfolded, () => container());

  const keepsMarks = createMemo(() => keptMarks(treeRows(), id => todoCount(id).total > 0 || ownedCount(connected.owned.read(id)) > 0));


  /** U38: mounting follows the first tree answer; fetch failure takes precedence. */
  const isEmpty = () => rail.nodes.length === 0 && rail.failure() === null;


  const [container, setContainer] = createSignal<HTMLElement>();
  provideFocusTarget("rail.selected", () => untrack(container)?.closest(".rail")?.querySelector<HTMLElement>("[data-selected].rail-row"));
  const [field, setField] = createSignal<HTMLTextAreaElement>();

  /** The focusable element of the row `id`: its tree item. */
  const rowElement = (id: string) => container()?.querySelector<HTMLElement>(`${ROW}[data-id="${CSS.escape(id)}"]`) ?? undefined;

  const [focused, setFocused] = createSignal<string | null>(null);
  // The row that unmounted while it had focus. ui-sdk's tree has moved focus to the row's parent by the time the rows settle, so `focused` no longer names it.
  let unmounted: string | null = null;

  // Focus is restored from the rows and focus as they are when the rows change, so the apply reads them as a snapshot.
  createEffect(rows, current => untrack(() => {
    const id = unmounted ?? focused();

    unmounted = null;

    if (!id || document.activeElement !== document.body && !container()?.contains(document.activeElement)) return;
    const visible = current.some(row => row.kind === "node" ? row.node.id === id : row.key === id);

    if (visible) return;
    const ancestors = id.startsWith("fold:") ? [id.slice(5).replace(/^internal:/, ""), ...ancestorsOf(topology(), id.slice(5).replace(/^internal:/, ""))] : ancestorsOf(topology(), id);
    const parent = ancestors.find(ancestor => current.some(row => row.kind === "node" && row.node.id === ancestor));

    if (!parent) {
      // U5991a: a row that left at once takes its focus with it; the first row left keeps the Rail's key history.
      focusFirstRowUnlessMoved(container);

      return;
    }

    const branch = id.startsWith("fold:") ? undefined : current.find(row => row.kind === "fold" && row.parent === parent &&
      row.group === (rail.nodes.find(node => node.id === id)?.visibility === "internal" ? "internal" : "idle"));

    const target = branch?.key ?? parent;
    setFocused(target);
    // U3800g: the restore runs at the next frame, after the drop's task.
    requestAnimationFrame(() => rowElement(target)?.focus());
  }));

  // A click or Enter opens the row chosen (SH21: a Door that needs you for a knock opens its sheet); attention never moves it to another node.
  const openRow = (id: string) => {
    const knocking = rail.nodes.find(each => each.id === id && knockerOf(each) !== null);

    if (knocking) setDialog({ kind: "knock", id, name: knocking.name }); else { setSelected([id]); rail.select(id); }
  };

  // The rows chosen: the tree owns range, toggle and select-all; a plain press and opening a row replace them. A letter never finds a row here: keys/stray.ts takes it (U7158).
  const [selected, setSelected] = createSignal<string[]>(() => rail.selected() === null ? [] : [rail.selected()!]);
  const isSelected = (id: string) => selected().includes(id);

  /** A drawn, enabled data row: the tree's select-all also takes section and fold branches and the rows a closed branch holds. */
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

  const selectedNodes = () => nodeRows().flatMap(row => isSelected(row.node.id) ? [row.node] : []);

  const removeSelection = (chosen = selectedNodes()) => {
    const before = nodeIds();
    const last = Math.max(...chosen.map(node => before.indexOf(node.id)));
    void menu.requestRemoveSelection(chosen, () => {
      void rail.refresh().then(() => {
        const survivors = new Set(nodeIds());
        const next = afterElseBefore(before, before[last]!, id => survivors.has(id));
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
    // A write shows at the next flush, so the row alone stands for the selection it just replaced.
    const chosen = outside ? [node] : selectedNodes();

    if (chosen.length < 2) return menu.open(node, rail.exitOf(node), x, y);

    return contextMenu(app, [
      { id: "group", label: copy.group, run: async () => {
        const ids = chosen.map(each => each.id);
        const added = rail.adding();
        // U5991a: the Rows show grouped now; the refreshed tree or a failure lifts the pending change.
        const outcome = await railCommand(rail, { item: node.id, draw: () => rail.drawGroup(ids, copy.newWorkstreamTitle), call: () => app.rpc("rail.group", { ids }) });

        if (outcome.kind !== "applied") return;
        const group = outcome.value;

        if (rail.collapsed().has(group.id)) rail.toggleCollapsed(group.id);
        added(group.id);
        setSelected([group.id]);
        setEditingName(group.id);
      } },
      ...laterEntry(app, rail, chosen), { id: "remove-selection", label: copy.removeAll, shortcut: "⇧⌘⌫", run: () => removeSelection(chosen) },
    ], x, y);
  };

  /** U31: exactly one row is reachable by Tab, the selected row when one exists, else the first; moving focus by key does not move it. */
  const tabbableId = createMemo(() => {
    const selected = rail.selected();
    const ids = nodeIds();

    return ids.find((id) => id === selected) ?? ids[0] ?? null;
  });

  /** U358, U6171a: `⇧⌘⌫` anywhere in the window takes the row menu's `remove` for the selected row; the selection then moves to the next row, else the previous, and focus stays in the Rail. A repeat acts on nothing. */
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
    const next = afterElseBefore(ids, node.id, each => each !== node.id);
    const go = (id: string) => { setSelected([id]); rail.select(id); focusRow(id); };

    menu.requestRemove(node, rail.exitOf(node), () => untrack(() => {
      if (next === undefined || rail.selected() !== node.id && !isSelected(node.id)) return;

      go(next);

      // U358: a failed removal returns its row, and the selection with it unless the user moved on.
      return () => untrack(() => { if (rail.selected() === next) go(node.id); });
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

  const { railStep, pointerOutside } = createRailDrag(rail, container, openRow);

  /** The index among all of `parent`'s other children for one counted among the shown ones: an Agent in the idle branch is still a sibling. */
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

  /** U6000a, U6000d: the row shows `starting` at once; launches fired while one is pending reach the Daemon in the order fired. Resolves with the new Agent's id. */
  const spawn = (prompt: string | null) => ({
    draw: () => rail.drawNew("agent", copy.newAgent, null, true),
    call: async () => (await launch(size => app.rpc("agent.spawn", { cwd: project.path, prompt, parent: null, model: null, effort: null, ...connected.machines.start() && { machine: connected.machines.start() }, ...size }))).id,
  });

  const spawnAgent = () => {
    if (!canSpawn()) return;
    const added = rail.adding();

    void railCommand(rail, { ...spawn(null), label: copy.newAgent, retry: spawnAgent }).then(outcome => {
      if (outcome.kind === "applied") added(outcome.value);
    });
  };

  const createWorkstream = () => void rail.createWorkstream();

  /** U427, U428: a Workstream's folder is its Door's, an Agent's is its Worktree's, else the Project's. */
  const directoryOf = (node: RailNode) => (isDoor(node) ? node.worktree?.path : undefined) ?? project.path;

  const opened = async (open: () => Promise<void>) => {
    const failed = await failureOf(open);

    if (failed !== null) failure.show(failed);
  };

  const rowIcons = (node: RailNode): Pick<RowActions, "folder" | "editor"> => ({
    folder: () => void opened(() => app.openTarget({ kind: "path", path: directoryOf(node), line: null })),
    editor: () => void opened(() => app.openInEditor(directoryOf(node))),
  });

  const agentActions = (node: RailNode, base: Pick<RowActions, "folder" | "editor">) => {
    const exit = rail.exitOf(node);
    const actions: Extract<RowActions, { kind: "agent" }> = { ...base, kind: "agent" };

    if (isMode(node)) actions.restart = {
      pending: menu.restartPending(node.id),
      run: () => { menu.restartRow(node.id); },
      menu: click => {
        if (!(click.currentTarget instanceof HTMLElement)) return;
        const box = click.currentTarget.getBoundingClientRect();
        void menu.open(node, rail.exitOf(node), box.left, box.bottom);
      },
    };

    if (menu.isRunning(node, exit)) Object.assign(actions, { stop: () => menu.requestStop(node, exit), ci: node.kind === "agent" && node.place !== undefined });
    else if (isMode(node) ? hasConversation(node) : isDoor(node) && node.can_resume) actions.play = () => (isMode(node) ? menu.playRow(node.id) : menu.requestRestart(node, exit));

    return actions;
  };

  const actionsOf = (node: RailNode): RowActions => {
    const base = rowIcons(node);

    switch (node.kind) {
      case "workstream": return { ...base, kind: "workstream" };
      case "group": case "extension": return { ...base, kind: "group" };
      case "agent": return agentActions(node, base);
    }
  };

  /** O11: whether a note has been in flight for 500 ms, when U81's `asking the Door…` shows. */
  const [asking, setAsking] = createSignal(false);

  /** Sends the task revision `sent` as a note to `door`, or as a new Agent's prompt; the composer closes unless newer typing waits. */
  const deliver = async (sent: { revision: string; destination: Destination }, prompt: string | null, door: string | null) => {
    const added = rail.adding();

    const retry = () => {
      const saved = retained.records().find(entry => entry.revision === sent.revision);

      // An unknown acceptance is never resent (U2773b).
      if (!saved || !canSpawn() || saved.status === "unknown") return;

      void submitPrompt(prompt, saved);
    };

    const slow = setTimeout(() => setAsking(true), 500);

    // A retry runs from the failure line after this Rail may have closed, so the send's field lives in its own root until the reply settles.
    const send = async (call: () => ReturnType<typeof railCommand<string | null>>) => {
      const { field, dispose } = createRoot(dispose => ({ field: createDraftField(connected.drafts, sent.destination, taskSchema, sent), dispose }));

      // Enter and Retry are the owner's own send, so a recovered task goes too.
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

  /** Sends `saved`, or the newest task revision, keeping the field's text first when no revision exists yet. */
  const submitPrompt = async (prompt: string | null, saved?: NonNullable<ReturnType<typeof task>>) => {
    // The kept draft shows in the list at the next flush; the send below reads it now.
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

  makeEventListener(document, "click", (event: MouseEvent) => {
    const recoversSpawn = failure.message()?.startsWith(`${copy.newAgent}: `);
    const usesRecovery = event.target instanceof Element && event.target.closest(".rail-command-notice, .rail-actions");

    if (!failure.retry() || recoversSpawn && !usesRecovery) {
      failure.clear();
      rail.clearWorkstreamFailure();
    }

    rail.clearStorageFailure();
  }, { capture: true });

  /** U32, U33: `⌘N` adds an Agent or returns to the open field; `⇧⌘N` opens the field. A kept key acts once. U31, U56, U358: the row menu acts on a focused row only; the keys of a control inside a row are its own. */
  registerKeys({ kind: "app" }, [
    { action: CHORDS["rail.move"], when: press => moveAgent.available(keyedRowIdAt(press, rail.selected())), capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return { available: () => !!id && !!focus?.isConnected && moveAgent.available(id), invoke: () => { if (id) moveAgent.open(id); } };
    } },
    { action: CHORDS["agent.restart-mode"], when: press => rail.nodes.some(node => node.id === keyedRowIdAt(press, rail.selected()) && isMode(node)), capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return {
        available: () => !!id && !!focus?.isConnected && daemonExit() === null && rail.nodes.some(node => node.id === id && isMode(node)),
        invoke: () => { if (id) menu.restartRow(id); },
      };
    } },
    { action: CHORDS["agent.new"], match: "key", capture: () => ({ available: () => composing() || canSpawn(), invoke: () => {
      if (composing()) field()?.focus();
      else spawnAgent();
    } }) },
    // The spread copies the chord's keys once, as the key table is built; `what` stays live.
    { action: untrack(() => ({ ...CHORDS["agent.new-with-prompt"], get what() { return isEmpty() ? copy.newWorkstreamTitle : copy.newAgentWithAPrompt; } })), match: "key", capture: () => ({ available: canSpawn, invoke: args => { if (isEmpty()) createWorkstream(); else openCompose(args?.prompt); } }) },
    { action: CHORDS["workstream.new"], capture: () => ({ available: canSpawn, invoke: createWorkstream }) },
    { action: CHORDS["mode.new"], capture: () => ({ available: canSpawn, invoke: () => setDialog({ kind: "create-mode" }) }) },
    { chords: ["ContextMenu", "Shift+F10"], when: (press) => focusedRowId(press) !== undefined, run: openMenuAtFocusedRow },
    // U6249d: Escape on a focused row dismisses the failure its line shows, as the line's Dismiss does.
    { chords: ["Escape"], when: press => shownFailure(focusedRowId(press)) !== undefined, run: press => rail.dismiss(shownFailure(focusedRowId(press))!) },
    { action: CHORDS["rail.remove"], capture: () => ({ available: () => (selectedNodes().length > 0 || rail.nodes.some((node) => node.id === rail.selected())) && daemonExit() === null, invoke: () => removeSelected(false) }) },
  ]);

  const rename = (when?: (press: KeyboardEvent) => boolean) => ({ action: CHORDS["rail.rename"], ...when && { when }, capture: (focus: Element | null) => {
    const id = rowIdAt(focus, rail.selected());

    return { available: () => !!id && !!focus?.isConnected && !focus?.closest("[data-dnd-dragging]") && daemonExit() === null && editingName() === null && rail.nodes.some(node => node.id === id), invoke: () => { if (id) setEditingName(id); } };
  } });

  registerKeys({ kind: "region", element: container }, [rename()]);
  registerKeys({ kind: "app" }, [rename(strandedRow), ...strandedRowKeys({ nodes: () => rail.nodes, ids: nodeIds, selected: rail.selected, collapsed: rail.collapsed, active: () => daemonExit() === null, toggle: rail.toggleCollapsed, go: next => { setSelected([next]); rail.select(next); focusRow(next); } })]);

  /** Restoring must not scroll before the window has placed focus (U100). */
  createEffect(
    rail.selected,
    (id) => {
      if (id === null || untrack(rail.restored)) return;

      queueMicrotask(() => rowElement(id)?.scrollIntoView({ block: "nearest" }));
    },
  );

  createEffect(container, element => {
    if (!element) return;
    guardCtrlClick(element, settleItems);
    rowKeys(element, () => ({ rows: treeRows(), ...dropRules }), moveTo);
    trackFocus(element, setFocused);
  });

  const holdScroll = holdingPlace();

  const [laterMount, setLaterMount] = createSignal<HTMLElement>();

  const Dock = (dock: { mount?: HTMLElement; children?: JSX.Element }) => {
    const mount = createMemo(() => dock.mount);

    return <Show when={mount()} fallback={dock.children}>{target => <Portal mount={target()}>{dock.children}</Portal>}</Show>;
  };

  return (
    <>
    <MovePicker replacement={rowElement} target={moveAgent.target()} destinations={moveAgent.destinations()} close={moveAgent.close} choose={(id, parent) => { void moveAgent.move({ id, parent, index: siblingsOf(topology(), parent).length }); }} /><SnoozePicker target={snoozer.target()} close={snoozer.close} choose={(id, until) => { void snoozer.snooze(id, until); }} />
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
        <Show when={connected.machines.names().length > 0}><StartMachine machines={connected.machines} /></Show>
      </Show>
      <Sortable.Root
        class="rail-sortable" ids={nodeIds()} external={projectTabDrop(otherProjects, id => rail.nodes.find(node => node.id === id))}
        tree={{
          rows: treeRows(),
          indent: railStep(),
          // U22: a release outside the Rail's box drops nothing, so a nest steps inside it.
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
      {/* U7156a: the Workstreams header's button stands beside the tree, which owns only its items; the stylesheet puts it in that header. */}
      <Show when={props.toggle && sectionRows().some(each => each.id === "workstreams") ? props.toggle : undefined}>{toggle => <RailToggle collapsed={toggle().collapsed} onToggle={toggle().onToggle} />}</Show>
      <AppTree<"multiple"> aria-label={copy.rail} aria-disabled={daemonExit() !== null ? "true" : undefined}
        items={items()} mode="multiple" expandOnPress={false} controller={controller}
        expanded={expanded()} onExpandedChange={applyExpanded}
        value={selected()} onValueChange={chooseRows}
      >
        <For each={[...sections, laterBand]}>{section => <Show when={sectionRows().find(each => each.id === section.id)}>
          <Dock mount={section.id === "later" ? laterMount() : undefined}>
          <div class={section.id === "later" ? "rail-section rail-later" : "rail-section"} role="group" aria-label={section.label}>
            <SectionHead icon={section.icon} label={section.label} count={section.id === "later" ? laterCount(topology()) : undefined} disclosure={{ value: `section:${section.id}`, open: bandOpen(rail, section.id), setOpen: open => setBandOpen(rail, section.id, open) }} />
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
                        // U3800d: a row reads its own subtree of the topology, so a move redraws only the rows whose subtree it changed.
                        const id = untrack(() => view().node.id);
                        onCleanup(() => { if (document.activeElement?.closest<HTMLElement>(ROW)?.dataset.id === id) unmounted = id; });
                        const below = createMemo(() => topology(), { equals: (a, b) => sameList(descendantsOf(a, id), descendantsOf(b, id)) });

                        return (
                        <Sortable.Item id={view().node.id} index={indexOf().get(view().node.id) ?? 0} disabled={daemonExit() !== null} fixed={isMode(view().node) || view().node.kind === "extension"}>{(parts) =>
                        <Show when={view().node.kind === "extension"} fallback={<RailRowView
                          row={view()}
                          topology={below()}
                          todos={todoCount(view().node.id)} marks={keepsMarks()(view().node.id)} selected={isSelected(view().node.id)}
                          actions={actionsOf(view().node)}
                          doorAction={<Show when={isWorkstream(view().node) && rail.exitOf(view().node) !== null && !connected.queue.entryOf(view().node.id)}><IconButton aria-label={rail.doorRetryable(view().node.id) ? copy.retryDoor : copy.startDoor} aria-disabled={rail.launching(view().node.id) ? "true" : "false"} onKeyDown={event => event.stopPropagation()} onClick={event => { event.stopPropagation(); failure.clear(); rail.clearWorkstreamFailure(); void rail.startDoor(view().node.id); }}><Icon name="play" /></IconButton></Show>}
                          rootDivider={view().depth === 0 && branches().has(view().node.id) && view().key !== sectionRows().find(each => each.id === section.id)?.rows[0]?.key}
                          copyWith={feedback => {
                            copied.set(id, feedback);

                            return () => { if (copied.get(id) === feedback) copied.delete(id); };
                          }}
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
                          onOpenMenu={(x, y) => void openSelectionMenu(view().node, x, y)}
                        />}><ExtensionRow row={view()} tabbable={tabbableId() === view().node.id} onOpen={() => openRow(view().node.id)} sortRef={parts.ref} /></Show>
                        }</Sortable.Item>
                        );
                      }}
                    </Show>
                    <Show when={fold()}>
                      {(view) => (
                        <TreeItem value={view().key} class="rail-fold row-wash row-wash-inert" data-id={view().key} aria-label={copy.foldLabel(view())}
                          style={{ "--indent": `calc(${view().depth} * var(--rail-step) + var(--rail-inset))` }}
                          onClick={click => { if (!click.defaultPrevented) setUnfolded(open => toggled(open, view().key.slice(5))); }}
                          render={tabStop(() => false)}>
                          <Trunks depth={view().depth} trail={view().trail} stem={view().open} />
                          <FoldContent label={copy.foldLabel(view())} glyph={<KindGlyph kind={view().status} decorative />} />
                          <TreeItemIndicator><Icon name="right" /></TreeItemIndicator>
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
          </Dock>
        </Show>}</For>
      </AppTree>
      </Sortable.Root>
    </div>
    </div>

      <RailDialogs dialog={dialog} close={() => setDialog(null)} menu={menu} rowElement={rowElement} />
      <RailConfirm menu={menu} rowElement={rowElement} />
      <RailFooter laterMount={setLaterMount} retained={retained} asking={asking} canSpawn={canSpawn} createWorkstream={createWorkstream} openCreateMode={() => setDialog({ kind: "create-mode" })} openAdopt={() => setDialog({ kind: "adopt-worktree" })} openShareLink={() => setDialog({ kind: "open-share-link" })} />
    </>
  );
};
