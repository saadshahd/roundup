import type { RailNode } from "@contracts/agent/RailNode";
import { KeyChip } from "../keys/KeyChip";
import { shortcutLabel } from "../keys/chords";
import { createTodoCreation } from "./creation";
import { todoDropTargets } from "./todoDropTargets";
import { rowTypeahead } from "../ui/RowCollection";
import type { createCopyFeedback } from "../ui/CopyButton";
import { captureFocus, queueFocus } from "../keys/focus";
import { createDelegateBoard, TodoAuto } from "./DelegateBoard";
import { createOwnerAssignment, createOwnerKeys, createOwnerPicker, createOwnersToOffer } from "./ownerAssignment";
import ListChecks from "@lucide/solid/icons/list-checks";
import { IconButton } from "../ui/IconButton";
import { contextMenu, linkEntries, openOnRelease } from "../ui/contextMenu";
import { registerKeys, type ActivationSource } from "../keys/registry";
import { copy } from "./copy";
import { shelfRowKeys } from "../shelf/keys";
import { createBulkDelete, ShelfActions } from "../shelf/BulkDelete";
import { createSelection } from "../shelf/selection";
import { Progress } from "../ui/Progress";
import { createDependencyGroups } from "./dependencyGroups";
import { createCountMotion, createFinishMotion } from "./finishMotion";
import { Icon } from "../ink/Icon";
import { EmptyState } from "../ink/EmptyState";
import { useTodoDraftFailure, todoDraftSchema } from "./EditableText";
import { registerOpener } from "../shelf/openItem";
import { createEffect, createMemo, createSignal, flush, For, onCleanup, Show, untrack, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useTabsContext } from "../ui/Tabs";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { homesToOffer } from "./homes";
import { ShelfRow } from "../ink/ShelfRow";
import { KindGlyph } from "../ink/KindGlyph";
import { useConnectedProject } from "../state/connectedProject";
import { changeFailureOf } from "../app/failureOf";
import { OpenRow } from "./OpenRow";
import { RowButton } from "./RowButton";
import { createSortedList } from "./sortedList";
import { Sortable } from "../ui/sortable";
import { Trunks, trailWith } from "../ui/TreeView";
import { shelfScope, sameOwner, ownerGroups, ownersOnRail } from "../shelf/scope";
import { ScopeAction } from "../shelf/ScopeAction";
import { OwnerGroups } from "../shelf/OwnerGroups";
import { NewWorkstream } from "./NewWorkstream";
import { OwnerCommand, OwnerPicker } from "./OwnerPicker";
import { CHORDS, CHORD_ROWS, type ChordName, chordsOf } from "../keys/chords";
import { HomePicker } from "./HomePicker";
import { afterElseBefore, nearest } from "../keys/survivor";
import { createListModel, focusRow, idOfRow, rowButtonOf, rowIdContaining, rowRef, survivorOf } from "./listModel";
import { triage } from "./triage";
import type { Choosing } from "./choosing";
import { reorderChange } from "./state";
import { useTodoList } from "./todoList";
import { TodoDrawer } from "./TodoDrawer";
import { shownTodos } from "./shownTodos";
import { doneTodos, nowTodos, offeredAsBlockers, planDrop, rowTopology, treeRows, type NestedRow } from "./todoView";

/** U3513a: the keys the quiet footer shows; Help lists the rest. */
const QUIET_KEYS: readonly ChordName[] = ["todo.triage-move", "todo.triage-assign", "todo.triage-done"];

/** The tree role a row takes at `level`. */
const rowAttributes = (level: number): JSX.HTMLAttributes<HTMLElement> => ({ role: "treeitem", "aria-level": level });

export const Todos = () => {
  const connected = useConnectedProject();
  const shelf = useContext(ShelfActions);
  const tabs = shelf ? useTabsContext() : null;

  connected.drafts.validate("todos", todoDraftSchema);

  const todos = useTodoList();
  const copied = new Map<number, ReturnType<typeof createCopyFeedback>>();

  const registerCopy = (id: number) => (feedback: ReturnType<typeof createCopyFeedback>) => {
    copied.set(id, feedback);

    return () => { if (copied.get(id) === feedback) copied.delete(id); };
  };

  const homeExists = (home: string | null) => home === null || connected.rail.nodes.some(node => node.id === home && node.kind === "workstream");

  const [typing, setTyping] = createSignal(false);
  const [createFailure, setCreateFailure] = createSignal<string | null>(null);
  useTodoDraftFailure(() => "new", typing);
  const shelfFailure = dismissable(() => todos.failure() || (!typing() ? createFailure() : null));
  createMessageToast({ started: true, get message() { return shelfFailure.message(); }, dismiss: shelfFailure.dismiss, recover: { run: () => todos.reload() } });
  const [unfolded, setUnfolded] = createSignal(false);
  const scope = shelfScope(connected);
  const selectedWorkstream = scope.home;

  const active = () => (!shelf || shelf.open()) && (tabs === null || tabs().value === "todos");
  const board = createDelegateBoard();

  const open = shownTodos(connected, todos);

  const requested = createMemo(() => {
    const agent = connected.padsRequest();

    return active() && agent ? todos.all().filter(todo => todo.creator.kind === "agent" && todo.creator.id === agent) : [];
  });

  const includes = (todo: TodoRow) => scope.includes(todo.home, todo.creator, todo.owner)
    || (todo.creator.kind === "agent" && todo.creator.id === connected.padsOwner());

  const done = createMemo(() => doneTodos(todos.all()).filter(includes));

  const inScope = createMemo(() => todos.all().filter(includes));

  const now = createMemo(() => nowTodos(inScope(), todos.handed() ?? [], new Set(connected.rail.nodes.filter(node => node.kind === "agent").map(node => node.id))));

  // U362 Chromium profile: per-row ownerGroups rebuilt Rail order for 7 s on 200 Todos.
  const owners = createMemo(() => ownersOnRail(connected));
  const groupOf = (todo: TodoRow) => owners().find(owner => sameOwner(owner.actor, todo.owner))?.id ?? "unassigned";

  const dependencyRows = createMemo(() => ownerGroups(connected, inScope(), todo => todo.owner).flatMap(group => treeRows(group.items)));
  const memberIds = createMemo(() => new Set(dependencyRows().flatMap(row => row.parent === null ? [] : [row.todo.id, row.parent])));
  const foldedDone = createMemo(() => done().filter(todo => !memberIds().has(todo.id)));
  const [closedGroups, setClosedGroups] = createSignal<readonly string[]>(["unassigned"]);

  const finishing = createFinishMotion({
    loaded: () => todos.isLoaded() && active(),
    key: () => connected.rail.selected() ?? "overview",
    done: createMemo(() => new Set(inScope().filter((todo) => todo.done).map((todo) => todo.id))),
    reduced: connected.reducedMotion,
    open: createMemo(() => open().map(todo => todo.id)),
    shown: (id, wasDone) => {
      if (wasDone && !memberIds().has(id)) return dependency.visible(id) && unfolded();
      const todo = inScope().find(todo => todo.id === id);

      return todo !== undefined && !hidden(todo);
    },
  });

  const dependency = createDependencyGroups({
    project: connected, key: () => connected.rail.selected() ?? "overview",
    keys: () => new Set(["overview", ...connected.rail.nodes.map(node => node.id)]),
    ids: () => new Set(todos.all().map(todo => todo.id)),
    loaded: () => todos.isLoaded() && active(),
    rows: dependencyRows,
    reduced: connected.reducedMotion,
    playing: () => !connected.reducedMotion() && (finishing.bar() || inScope().some(todo => finishing.row(todo.id))),
    group: id => groupOf(todos.byId().get(id)!),
    shown: id => {
      const todo = todos.byId().get(id);

      return !!todo && !closedGroups().includes(groupOf(todo));
    },
    focusAfterClose: closing => {
      const kept = rowIdContaining(document.activeElement);

      if (kept === undefined || !closing.has(kept)) return;
      const order = dependencyRows().map(row => row.todo.id);
      const at = order.indexOf(kept);

      queueFocus(() => {
        const active = document.activeElement;
        const current = rowIdContaining(active);

        if (active && active !== document.body && (current === undefined || !closing.has(current))) return;
        const candidates = [...order.slice(at + 1), ...order.slice(0, at).reverse()];

        const target = candidates.find(id => {
          const todo = todos.byId().get(id);

          return todo && !todo.done && !closing.has(id) && !hidden(todo);
        });

        if (target === undefined || !focusRow(target)) plusButton?.focus();
      });
    },
  });

  const { hidden, openOrder } = createListModel({ rows: dependencyRows, visible: id => dependency.visible(id), closedGroups, groupOf });

  // U3770: a Todo ticked in the open list stays in it, drawn done, until its motion ends, then moves to the done fold.
  const finishingRow = (todo: TodoRow) => todo.done && finishing.row(todo.id);

  const listed = createMemo(() => {
    const order = finishing.order();
    const kept = new Set([...order, ...memberIds()]);

    return inScope().filter(todo => kept.has(todo.id));
  });

  const selection = createSelection(() => [...listed().filter(todo => !hidden(todo)), ...(unfolded() ? foldedDone() : [])].map(todo => todo.id), () => connected.rail.selected() ?? "overview", id => rowButtonOf(id));

  const progressCount = createCountMotion(() => `${done().length}/${inScope().length}`, finishing.bar);

  const target = (todo: TodoRow) => ({ id: todo.id, label: todo.title });

  const bulk = createBulkDelete({
    app: connected.app,
    selected: selection.selected,
    afterRemoval: selection.afterRemoval,
    focused: selection.focused,
    hide: todos.hide, unhide: todos.unhide,
    targets: () => [...open(), ...(unfolded() ? done() : [])].map(target),
    done: () => done().map(target),
    context: () => connected.rail.selected() ?? "overview",
    noun: copy.todos,
    replace: selection.replace, clear: selection.clear, cancelSelection: selection.cancel,
    blocked: () => connected.drafts.undo.pending() || connected.drafts.undo.uncertain(),
    remove: ids => connected.drafts.undo.removeTodos(ids, shelf ? "shelf" : "todos", Object.fromEntries([...listed(), ...foldedDone(), ...done()].map(todo => [todo.id, todo.title]))),
    reload: async () => {
      await todos.reload();

      return todos.failure();
    },
    // The caller reads the targets next: they include the done rows once this returns.
    reveal: () => { setUnfolded(true); flush(); },
  });

  shelfRowKeys({ focused: selection.focused, clicked: selection.clicked, move: (id, event) => { if (!bulk.pending()) selection.move(id, event); }, remove: id => bulk.ask(false, id) });

  const selectionKey = (todo: TodoRow, event: KeyboardEvent) => {
    bulk.key(event);

    if (!bulk.pending()) selection.key(todo.id, event);
  };

  const pending = createMemo(() => todos.pending().filter(includes));
  const isEmpty = createMemo(() => todos.isLoaded() && inScope().length === 0 && pending().length === 0);
  createEffect(
    () => inScope().filter(todo => finishing.row(todo.id) && hidden(todo)).map(todo => todo.id),
    ids => untrack(() => { for (const id of ids) finishing.rowEnded(id); }),
  );

  const [dragging, setDragging] = createSignal(false);
  const [filed, setFiled] = createSignal(0);
  const [choosing, setChoosing] = createSignal<Choosing | null>(null);

  // SAFETY: the kind test just made the union member `kind`.
  const chosenAs = <K extends Choosing["kind"]>(kind: K) => (choosing()?.kind === kind ? (choosing() as Extract<Choosing, { kind: K }>) : null);

  const picking = () => chosenAs("owner");
  const moving = () => chosenAs("home");
  const naming = () => chosenAs("name")?.id ?? null;
  const advanceOf = (kind: "owner" | "home" | "comment") => chosenAs(kind)?.advance;

  const choose = (kind: "owner" | "home", id: number, anchor: HTMLElement) => setChoosing({ kind, id, anchor, focus: captureFocus(true), advance: captureAdvance(id) });
  const chooseComment = (id: number) => setChoosing({ kind: "comment", id, focus: captureFocus(), advance: captureAdvance(id) });

  const pickFails = new Map<number, { show: (message: string | null) => void; message: () => string | null; rename: () => void }>();

  const targets = todoDropTargets(connected, todos);

  const sorted = createSortedList({
    ids: () => open().map((todo) => todo.id),
    all: todos.all,
    reload: todos.reload,
    call: (params) => todos.ask(params.id, reorderChange(todos.all(), params.id, params.before), () => connected.app.rpc("todo.reorder", params)),
    reducedMotion: connected.reducedMotion,
    home: {
      target: targets.home,
      move: (id, home) => todos.ask(id, { kind: "home", asked: home, base: todos.byId().get(id)?.home ?? null }, () => connected.app.rpc("todo.move", { id, home })),
    },
    owner: {
      target: targets.owner,
      assign: (id, owner) => todos.ask(id, { kind: "owner", asked: owner, base: todos.byId().get(id)?.owner ?? null }, () => connected.app.rpc("todo.assign", { id, owner })),
    },
  });

  onCleanup(todos.onContradicted((id, message) => sorted.show(id, message)));

  // U138, U3709: reordering retained DOM nodes can lose native focus without mounting a new button.
  let nestFocus: number | null = null;
  let nestPermission = captureFocus();

  createEffect(() => open().map(todo => todo.blockers.join()), () => {
    const id = nestFocus;

    if (id === null) return;
    queueMicrotask(() => {
      if (nestFocus !== id) return;
      nestFocus = null;

      if (document.activeElement === document.body || document.activeElement === null) nestPermission(() => rowButtonOf(id)?.focus({ preventScroll: true }));
    });
  });

  /** U3709, U3711: Tab nests a row under the one above it and ⇧Tab un-nests it, each one `todo.setBlockers`; the Daemon refuses a cycle (T4). */
  const nestOf = (todo: TodoRow, parent: number | null, above: TodoRow | null, first: boolean) => {
    const call = (blockers: number[]) => async () => {
      sorted.stop();
      const advance = captureAdvance(todo.id);
      nestPermission = captureFocus();
      nestFocus = advance ? null : todo.id;

      const message = await changeFailureOf(() => connected.app.rpc("todo.setBlockers", { id: todo.id, blockers }));

      if (message !== null) nestFocus = null;
      else await advance?.();

      return message;
    };

    return {
      in: first || above === null || parent === above.id || !offeredAsBlockers({ ...todo, blockers: [] }, todos.all()).some(other => other.id === above.id) ? null : call([above.id, ...todo.blockers.filter((id) => id !== above.id)]),
      out: parent === null ? null : call(todo.blockers.filter((id) => id !== parent)),
    };
  };

  /** U3710, U3711: a drop sets blockers, then order once that resolves; a refusal shows on the row and the Daemon's list stays. */
  const dropOf = async (rows: NestedRow[], flat: TodoRow[], id: number, parent: number | null, index: number) => {
    const plan = planDrop(rows, flat, todos.all(), id, parent, index);

    if (plan.blockers !== undefined) {
      const blockers = plan.blockers;
      nestPermission = captureFocus();
      nestFocus = id;
      const message = await changeFailureOf(() => connected.app.rpc("todo.setBlockers", { id, blockers }));

      if (message !== null) {
        nestFocus = null;
        sorted.show(id, message);

        return message;
      }
    }

    if (plan.before === undefined) return null;
    const message = await sorted.reorderTo(id, plan.before);

    sorted.show(id, message);

    return message;
  };

  let plusButton: HTMLButtonElement | undefined;

  const requestedOpen = createMemo(() => requested().filter(todo => !todo.done));

  createEffect(() => ({ items: requested(), anyDone: requested().some(todo => todo.done), anyOpen: requestedOpen().length > 0 }), ({ items, anyDone, anyOpen }) => {
    if (!items.length) return;

    if (anyDone) setUnfolded(true);

    if (anyOpen) return;
    const first = items[0]!;

    queueFocus(() => {
      const target = rowButtonOf(first.id);

      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: "nearest" });
    });
    connected.finishPadsRequest();
  });

  /** U3720: the owner list closes with focus back on the row, found again after the refetch. */
  const stopPicking = () => {
    const id = picking()?.id;

    if (id === undefined) return;
    setChoosing(null);
    queueFocus(() => rowButtonOf(id)?.focus());
  };

  // U3720: a chosen Todo moves to its new group's row once `todo.updated` has refetched, which replaces the row that had focus.

  const { revealed, arrivals, setRevealed, setRegrouped, assign } = createOwnerAssignment({
    connected, todos, advance: () => advanceOf("owner"), fail: (id, message) => pickFails.get(id)?.show(message),
  });

  const requestedGroups = createMemo(() => [...arrivals(), ...requestedOpen().map(groupOf)]);

  createOwnerPicker({ todos,
    when: event => (!triage.on() || triageTarget(event)?.done === false) && (triage.on() || !rowTypeahead(event)),
    pick: (id, anchor) => choose("owner", id, anchor),
  });

  createOwnerKeys({ connected, todos, active, assign });

  const offers = createOwnersToOffer(connected, () => todos.byId().get(picking()?.id ?? -1));

  // U138: a completed Todo leaves the open list only once its `todo.updated` Event has refetched it, so the row to focus
  // is saved here until this list no longer carries `id`, then it is given to that target, else to the `+` button — but
  // only while focus is still unclaimed (null or the page body), so a request that outlives the user moving focus
  // elsewhere (typing in U16's field, Tab into the pane) never yanks it back.
  const rows = { get: rowButtonOf };
  const [awaitingFocus, setAwaitingFocus] = createSignal<{ id: number; target: number | null; reopening: boolean; focus: ReturnType<typeof captureFocus> }[]>([]);

  createEffect(() => ({ openIds: new Set(open().map((todo) => todo.id)), doneIds: new Set(done().map((todo) => todo.id)), waiting: awaitingFocus() }), ({ openIds, doneIds, waiting }) => {
    const remains = (request: { id: number; reopening: boolean }) => (request.reopening ? doneIds : openIds).has(request.id);

    if (waiting.every(remains)) return;

    setAwaitingFocus(
      waiting.filter((request) => {
        if (remains(request)) return true;

        // The row leaves the page one round after the lists this effect reads change; the move waits for it.
        queueMicrotask(() => request.focus(() => {
          if (document.activeElement === null || document.activeElement === document.body) {
            const target = request.target !== null ? rows.get(request.target) : undefined;

            if (target && !target.closest("[hidden], [inert]")) target.focus();

            if (document.activeElement === null || document.activeElement === document.body) plusButton?.focus();
          }
        }));

        return false;
      }),
    );
  });

  const { creationHome, openField, field } = createTodoCreation({
    homeExists, typing, setTyping, createFailure, setCreateFailure,
    setFiled, active, scope, selectedWorkstream, plusButton: () => plusButton, section: () => section,
  });


  // U153: a row is selected while the Drawer it opened is the one open.
  const [shown, setShown] = createSignal<{ id: number; content: () => JSX.Element } | null>(null);
  const selectedId = () => (shown() !== null && connected.drawer.content() === shown()?.content ? shown()?.id : undefined);

  const show = (todo: TodoRow, source: ActivationSource, order = dependencyRows().filter(row => listed().some(todo => todo.id === row.todo.id) && !hidden(row.todo) || unfolded() && foldedDone().some(todo => todo.id === row.todo.id)).map(row => row.todo.id)) => {
    chooseComment(todo.id);

    const content = () => <TodoDrawer id={todo.id} todos={todos} order={order} region={shelf ? "shelf" : "todos"} onNavigate={id => { if (todos.byId().has(id)) show(todos.byId().get(id)!, "key", order); }} onComment={focus => focus(() => {
      const advance = untrack(() => advanceOf("comment"));

      if (!triage.on() || !advance) return;
      connected.drawer.close("key");
      void advance(captureFocus());
    })} />;

    setShown({ id: todo.id, content });
    connected.drawer.open(content, source, { kind: "todo", project: connected.project.path });
  };

  // U5240b: the Switcher opens a Todo through its Rail row, so the row reads as selected. U3721a: `⌘K B` opens the focused row, or the first selected one.
  onCleanup(registerOpener("todo", id => {
    const todo = todos.byId().get(Number(id));

    if (!todo) return false;
    show(todo, "key");

    return true;
  }, () => selection.focused() ?? selection.selected()[0]));

  const toggle = async (todo: TodoRow) => {
    const focus = captureFocus();
    const reopening = todo.done;
    const advance = !reopening ? captureAdvance(todo.id) : undefined;
    const target = survivorOf(untrack(() => reopening ? foldedDone().map(each => each.id) : openOrder()), todo.id) ?? null;

    const message = await changeFailureOf(() => reopening
      ? connected.app.rpc("todo.reopen", { id: todo.id })
      : connected.app.rpc("todo.complete", { id: todo.id }));

    if (message === null && advance) await advance();
    else if (message === null) setAwaitingFocus((waiting) => [...waiting, { id: todo.id, target, reopening, focus }]);

    return message;
  };

  // U3751 to U3754: Todo triage mode. One flag; every key runs today's action on the focused row.
  let section: HTMLElement | undefined;
  const triageButton = () => section?.closest(".shelf")?.querySelector<HTMLButtonElement>("[data-triage-toggle]") ?? section?.querySelector<HTMLButtonElement>("[data-triage-toggle]");

  // U3474b: retain rendered order before a picker, editor or mutation can move the row.
  const captureAdvance = (id: number) => {
    if (!triage.on()) return undefined;
    const focus = captureFocus();
    const order = untrack(openOrder);

    return async (permission = focus) => {
      await todos.reload();

      if (triage.on()) finishing.settle();
      // The regrouped tree reconciles and the picker dismisses before the next paint.
      requestAnimationFrame(() => permission(() => {
        if (!triage.on() || !section?.isConnected || todos.failure() !== null) return;
        const kept = document.activeElement;

        if (kept instanceof Element && kept !== document.body && !kept.closest(".todos-tab, .owner-picker, .todo-comment-field, .todo-comments-send")) return;
        const open = new Set(untrack(openOrder));
        const next = afterElseBefore(order.map(String), String(id), each => open.has(Number(each)));

        if (next === undefined || !focusRow(Number(next))) triageButton()?.focus();
      }));
    };
  };

  let entry: { id: number | undefined; order: readonly number[] } | null = null;

  const homeOffers = () => homesToOffer(connected.rail.nodes, todos.byId().get(moving()?.id ?? -1)?.home ?? null);

  const stopMoving = () => {
    const id = moving()?.id;

    if (id === undefined) return;
    setChoosing(null);
    queueFocus(() => focusRow(id));
  };

  // U6236b: a picker whose Todo is gone has no row to sit against, so it closes.
  const rowOf = (target: { id: number } | null) => target && rowButtonOf(target.id);
  const gone = (target: { id: number } | null) => target && !todos.byId().has(target.id);

  createEffect(() => ({ picking: gone(picking()), moving: gone(moving()) }), ({ picking, moving }) => untrack(() => {
    if (picking) stopPicking();

    if (moving) stopMoving();
  }));

  const focusFirst = () => {
    const first = openOrder()[0];

    if (first === undefined || !focusRow(first)) triageButton()?.focus();
  };

  const enterTriage = () => {
    const order = openOrder();
    const kept = idOfRow(document.activeElement);
    const start = kept !== undefined && order.includes(kept) ? kept : order[0];

    entry = { id: start, order: [...order] };
    triage.set(true);

    if (start === undefined || !focusRow(start)) triageButton()?.focus();
  };

  /** U3751: the row that had focus at entry, else the nearest open one in the order the list had then. */
  const leaveTriage = () => {
    const kept = entry;

    entry = null;
    triage.set(false);

    if (!kept) return;

    const open = new Set(openOrder());
    const near = kept.id === undefined ? undefined : nearest(kept.order.map(String), String(kept.id), each => open.has(Number(each)));

    if (near === undefined || !focusRow(Number(near))) triageButton()?.focus();
  };

  createEffect(() => triage.on(), enabled => { section?.closest(".shelf")?.setAttribute("data-triage", enabled ? "on" : "off"); });
  createEffect(() => connected.rail.selected(), () => { entry = null; triage.set(false); }, { defer: true });
  const activeTab = createMemo(() => tabs?.().value);
  createEffect(activeTab, () => { entry = null; triage.set(false); }, { defer: true });
  onCleanup(() => { triage.set(false); section?.closest(".shelf")?.setAttribute("data-triage", "off"); });

  const clearFailures = () => pickFails.forEach(failure => failure.show(null));

  const triageTarget = (event: KeyboardEvent) => todos.byId().get(idOfRow(event.target instanceof Element ? event.target : null) ?? -1);

  const canTriage = (event: KeyboardEvent, nesting = false) => triage.canKey(event, section, !tabs || tabs().value === "todos", nesting);

  const triageKey = (name: ChordName, run: (todo: TodoRow, button: HTMLButtonElement) => void, press?: string) => ({
    action: CHORDS[name], press, searchable: false as const,
    when: (event: KeyboardEvent) => triage.on() && canTriage(event) && triageTarget(event)?.done === false,
    capture: (focus: Element | null) => {
      const id = idOfRow(focus);
      const todo = id === undefined ? undefined : todos.byId().get(id);

      return { available: () => triage.on() && active() && focus instanceof HTMLButtonElement && focus.isConnected && !focus.closest("[hidden], [inert]") && document.activeElement === focus && todo !== undefined && todos.byId().get(todo.id)?.done === false && (name !== "todo.triage-workstream" || homesToOffer(connected.rail.nodes, todo.home).length > 0), invoke: () => { if (todo && focus instanceof HTMLButtonElement) run(todo, focus); } };
    },
  });

  const moveHome = async (id: number, home: string | null) => {
    const focus = captureFocus();
    const advance = advanceOf("home");
    clearFailures();
    const message = await todos.ask(id, { kind: "home", asked: home, base: todos.byId().get(id)?.home ?? null }, () => connected.app.rpc("todo.move", { id, home }));

    pickFails.get(id)?.show(message);

    if (message === null && advance) await advance(focus);
    else if (message === null) setAwaitingFocus(waiting => [...waiting, { id, target: survivorOf(untrack(openOrder), id) ?? null, reopening: false, focus }]);
  };

  registerKeys({ kind: "app" }, [
    {
      chords: untrack(() => [...CHORD_ROWS.filter(row => row.inTriage && row.name !== "todo.triage-leave").flatMap(row => chordsOf(row)), ...chordsOf(CHORDS["todo.assign"])]),
      when: event => triage.on() && canTriage(event, true) && triageTarget(event)?.done !== false && (!event.shiftKey || event.code === "Tab"),
      run: focusFirst,
    },
    {
      action: CHORDS["todo.triage-enter"], searchable: false,
      when: event => !triage.on() && canTriage(event) && !rowTypeahead(event),
      capture: focus => ({ available: () => !triage.on() && section?.isConnected === true && focus?.isConnected === true && (focus === document.body || !!focus.closest(".shelf, .shelf-tabs")) && !focus.closest("input,textarea,select,[contenteditable]") && (!tabs || tabs().value === "todos"), invoke: enterTriage }),
    },
    {
      action: CHORDS["todo.triage-leave"], searchable: false,
      when: event => triage.on() && canTriage(event),
      capture: focus => ({ available: () => triage.on() && focus?.isConnected === true && (focus === document.body || !!focus.closest(".shelf, .shelf-tabs")) && !focus.closest("input,textarea,select,[contenteditable]"), invoke: leaveTriage }),
    },
    ...["KeyJ", "KeyK"].map(press => triageKey("todo.triage-move", todo => {
      const order = untrack(openOrder);
      const at = order.indexOf(todo.id);

      if (at !== -1) focusRow(order[Math.min(order.length - 1, Math.max(0, at + (press === "KeyJ" ? 1 : -1)))]!);
    }, press)),
    triageKey("todo.triage-assign", (todo, button) => {
      clearFailures();
      choose("owner", todo.id, button);
    }),
    triageKey("todo.triage-workstream", (todo, button) => {
      if (homesToOffer(connected.rail.nodes, todo.home).length === 0) return;
      clearFailures();
      choose("home", todo.id, button);
    }),
    triageKey("todo.triage-done", (todo) => {
      clearFailures();
      void toggle(todo).then(message => pickFails.get(todo.id)?.show(message));
    }),
    triageKey("todo.triage-comment", (todo) => {
      if (selectedId() !== todo.id) show(todo, "key");
      triage.askComment(todo.id);
      chooseComment(todo.id);
    }),
  ]);

  /** U2694b: Complete (only for open Todos), Send to Agent ▸, Copy Link, Delete, as the system menu of a row; Delete asks as U461 does. */
  const todoMenu = (event: MouseEvent) => {
    const row = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-todo]") : null;
    const todo = row ? todos.byId().get(Number(row.dataset.todo)) : undefined;

    if (todo === undefined) return;

    const order = treeRows(ownerGroups(connected, listed(), item => item.owner).find(group => group.items.some(item => item.id === todo.id))?.items ?? []).map(row => row.todo.id);

    openOnRelease(event, (x, y) => void contextMenu(connected.app, [
      { id: "open", label: copy.openDraft, run: () => show(todo, "pointer") },
      ...(pickFails.get(todo.id)?.message() ? [{ id: "dismiss", label: copy.dismissFailure, run: () => pickFails.get(todo.id)?.show(null) }] : []),
      { id: "rename", label: copy.rename, run: () => pickFails.get(todo.id)?.rename() },
      { id: "assign", label: copy.assign, run: () => { const anchor = rowButtonOf(todo.id);

 if (anchor) setChoosing({ kind: "owner", id: todo.id, anchor, focus: captureFocus(true) }); } },
      ...(!todo.done ? [
        { id: "move-up", label: copy.moveUp, enabled: order.indexOf(todo.id) > 0, run: () => sorted.step(todo.id, -1, order) },
        { id: "move-down", label: copy.moveDown, enabled: order.indexOf(todo.id) < order.length - 1, run: () => sorted.step(todo.id, 1, order) },
      ] : []),
      { id: "move", label: copy.move, children: homesToOffer(connected.rail.nodes, todo.home).map(home => ({ id: `home:${home.home ?? "root"}`, label: home.name, run: () => moveHome(todo.id, home.home) })) },
      ...(!todo.done ? [{ id: "complete", label: copy.complete, run: () => void toggle(todo) }] : []),
      ...linkEntries(connected.app, { kind: "todo", id: todo.id }, connected.rail.nodes, (node) => connected.rail.exitOf(node) === null, setCreateFailure, () => setCreateFailure(null), copied.get(todo.id)),
      { id: "delete", label: copy.delete, run: () => { selection.replace([todo.id]); bulk.ask(false, todo.id); } },
    ], x, y));
  };

  const groupAttributes = (id: number, level: number): JSX.HTMLAttributes<HTMLElement> => ({ ...rowAttributes(level), "aria-expanded": dependency.expanded(id) ? "true" : "false", "aria-controls": `todo-group-${id}`, "aria-owns": `todo-group-${id}` });

  return (
    <section data-history-region={shelf ? "shelf" : "todos"} aria-label={copy.todos} tabindex={inScope().length === 0 ? 0 : undefined} class="todos-tab" onContextMenu={todoMenu} ref={section}>
      <OwnerCommand active={active} selected={() => selection.focused() ?? (selection.selected().length === 1 ? selection.selected()[0] : undefined)} todos={todos} connected={connected} assign={assign} />
      <ScopeAction tab="todos">
        <Show when={inScope().length > 0}>
          <div class="todo-progress" data-todo-progress>
            <Progress label={copy.todosDoneBar} max={inScope().length} value={done().length} motion={finishing.bar()} onMotionEnd={finishing.barEnded}>
              <span ref={progressCount} class="todo-progress-count" data-state="" data-todo-count>{done().length}/{inScope().length}</span>
            </Progress>
          </div>
        </Show>
        <button
          data-button="add"
          type="button"
          aria-label={copy.addTodoTo(scope.label())}
          class="shelf-add"
          ref={(button) => (plusButton = button)}
          onClick={() => openField()}
        >
          <Icon name="plus" />
          <span>{copy.todo}</span>
        </button>
        <IconButton class="shelf-triage" data-triage-toggle aria-label={copy.triage} aria-pressed={`${triage.on()}`} action="todo.triage-enter" onClick={() => triage.on() ? leaveTriage() : enterTriage()}><ListChecks class="icon" aria-hidden="true" width={16} height={16} stroke-width={1.75} /></IconButton>
        <TodoAuto home={selectedWorkstream} />
      </ScopeAction>
      <Show when={isEmpty() && !typing() && !todos.failure() && !createFailure()}>
        <EmptyState art="running" {...{ title: copy.noTodosYet }} line={copy.emptyTodosLine} action={<button type="button" data-button="primary" onClick={() => openField()}>{copy.addTodoWord}</button>} />
      </Show>
      <Show when={listed().length + pending().length > 0}>
        <OwnerGroups mark={group => <Show when={board.digit(group)}>{digit => <span class="todo-owner-digit"><KeyChip keys={shortcutLabel(`Digit${digit()}`)} /></span>}</Show>} detail={group => <Show when={group.id === "unassigned" && connected.rail.nodes.find((node): node is Extract<RailNode, { kind: "workstream" }> => node.kind === "workstream" && node.id === selectedWorkstream())?.auto}><p class="todo-auto-handling">{copy.todoAutoHandling}</p></Show>} count={group => group.items.filter(todo => !finishingRow(todo)).length} onClosedChange={setClosedGroups} groups={() => ownerGroups(connected, [...listed(), ...pending()], todo => todo.owner)} dragging={dragging} bare={() => connected.rail.nodes.find(node => node.id === connected.rail.selected())?.kind === "agent" ? connected.rail.selected() : null} reveal={revealed} focus={() => requestedOpen()[0] ? groupOf(requestedOpen()[0]!) : null} focusItem={() => rowButtonOf(requestedOpen()[0]?.id ?? -1)} onFocused={connected.finishPadsRequest} arrivals={requestedGroups} unfold={() => filed() + todos.revealed()}>{group => {
        const tree = createMemo(() => treeRows(group().items.filter(todo => !pending().includes(todo))));
        const topology = createMemo(() => rowTopology(tree()));
        const branches = () => topology().rows.flatMap((row, at) => topology().firstChild[at] === null ? [] : [row.todo.id]);
        const placeOf = (id: number) => tree()[topology().index.get(id) ?? -1] ?? { level: 1, parent: null };

        const renderChildren = (parent: number | null, trail: () => number = () => 0): JSX.Element => {
          const children = createMemo(() => topology().children(parent).map(row => row.todo));

          return <For each={children()}>{(todo, sibling) => {
            const at = () => topology().index.get(todo.id)!;
            const members = () => dependency.groups().get(todo.id);
            const total = () => members()?.total ?? 0;
            const completed = () => members()?.done ?? 0;
            const row = { get level() { return placeOf(todo.id).level; }, get parent() { return placeOf(todo.id).parent; }, get trail() { return this.level > 1 ? trailWith(trail(), this.level - 2, sibling() < children().length - 1) : 0; } };

            return <Sortable.Item id={String(todo.id)} index={at()}>{parts => {
            // Each drawn row keeps its own record: a leaf becoming a branch draws a second row, and the first one's cleanup must not remove its successor.
            const draw = (itemProps: () => JSX.HTMLAttributes<HTMLElement>) => {
            let registered: HTMLButtonElement | null = null;

            return (
            <OpenRow
              copyWith={registerCopy(todo.id)}
              disclosure={<Show when={total() > 0}><IconButton icon="expand" aria-label={copy.toggleTodoGroup(todo.title)} aria-controls={`todo-group-${todo.id}`} aria-expanded={dependency.expanded(todo.id) ? "true" : "false"} data-group-toggle={todo.id}
                onClick={event => {
                  const content = document.getElementById(`todo-group-${todo.id}`);
                  const open = dependency.expanded(todo.id);

                  if (open && content?.contains(document.activeElement)) event.currentTarget.focus();
                  event.stopPropagation();
                  dependency.setExpanded(todo.id, !open);

                  // A toggle writes every group of this owner as shown: the explicit-fold cache then holds what the user sees, not the automatic defaults.
                  for (const id of branches()) if (id !== todo.id) dependency.setExpanded(id, dependency.expanded(id));
                }}><Icon name={dependency.expanded(todo.id) ? "down" : "right"} /></IconButton></Show>}
              aggregateMotion={dependency.strike(todo.id)}
              groupComplete={total() ? dependency.complete(todo.id) : undefined}
              groupProgress={<Show when={total() > 0}><Progress label={copy.todosDoneIn(todo.title)} max={total()} value={completed()} motion={dependency.bar(todo.id)} onMotionEnd={() => dependency.barEnded(todo.id)}><span class="todo-progress-count" data-state="">{completed()}/{total()}</span></Progress></Show>}
              current={now().has(todo.id)}
              motion={finishing.row(todo.id)}
              onMotionEnd={() => finishing.rowEnded(todo.id)}
              treeItem={itemProps()}
              todo={todo}
              selected={selection.isSelected(todo.id) || selectedId() === todo.id}
              pressed={selection.isSelected(todo.id)}
              selectionActive={selection.selected().length > 0}
              onPick={(item, event) => !bulk.pending() && selection.click(item.id, event)}
              onSelectionKey={selectionKey}
              known={todos.byId()}
              onOpen={show}
              onToggle={toggle}
              onAssign={(item, anchor) => choose("owner", item.id, anchor)}
              failWith={(show, message, rename) => pickFails.set(untrack(() => todo.id), { show, message, rename })}
              sorted={sorted.row(todo.id, parts, () => tree().map(({ todo }) => todo.id))}
              place={row} connections={<Trunks depth={row.level - 1} trail={row.trail} stem={total() > 0 && dependency.expanded(todo.id)} />}
              nest={nestOf(todo, row.parent, tree().slice(0, at()).findLast(row => !row.todo.done)?.todo ?? null, at() === 0)}
              registerRow={(id, row) => {
                if (row) {
                  registered = row;
                  rowRef(id, row);
                  selection.register(id, row);
                } else if (registered && rowButtonOf(id) === registered) {
                  rowRef(id, null, registered);
                  selection.register(id, null);
                }
              }}
            />
            );
            };

            return (
            <Show when={total() > 0} fallback={draw(() => rowAttributes(row.level))}>
              <div class="todo-dependency" role="presentation" data-level={row.level} data-structural-motion={String(dependency.moving())} data-complete={String(dependency.complete(todo.id))}>
                {draw(() => groupAttributes(todo.id, row.level))}
                <div id={`todo-group-${todo.id}`} class="todo-group-body" role="group" hidden={!dependency.expanded(todo.id)} inert={!dependency.expanded(todo.id)} aria-hidden={dependency.expanded(todo.id) ? "false" : "true"}
                  data-open={dependency.expanded(todo.id) ? "" : undefined} data-closed={dependency.expanded(todo.id) ? undefined : ""}><div class="todo-group-content">{renderChildren(todo.id, () => row.trail)}</div></div>
              </div>
            </Show>
              );
            }}</Sortable.Item>;
        }}</For>;
        };

        return <>
        <For each={group().items.filter(todo => pending().includes(todo))}>{todo => <ShelfRow class="todo-row todo-inset" data-todo={todo.id} data-pending="true" glyph={<span><KindGlyph kind="idle" /></span>} head={<div class="row-head"><span class="shelf-title">{todo.title}</span></div>} />}</For>
        <Sortable.Root class="todo-list shelf-list" ids={tree().map((row) => String(row.todo.id))} external={sorted.external} onDrag={setDragging} tree={{
          rows: tree().map((row) => ({ id: String(row.todo.id), parent: row.parent === null ? null : String(row.parent) })),
          get indent() { return parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--tree-step")) || 24; },
          inset: (element) => {
            const styles = getComputedStyle(element);

            return Number.parseFloat(styles.paddingInlineStart) - Number.parseFloat(styles.getPropertyValue("--space-2"));
          },
          nests: () => true,
          onMove: (move) => dropOf(tree(), group().items.filter(todo => !pending().includes(todo)), Number(move.id), move.parent === null ? null : Number(move.parent), move.index),
          // A drop lands as shown only if its plan changes something and the Todo then nests under the parent shown: a nest that makes a cycle, or one under another first blocker, does not.
          accepts: (move) => {
            const id = Number(move.id), parent = move.parent === null ? null : Number(move.parent);
            const items = group().items.filter(todo => !pending().includes(todo));
            const plan = planDrop(tree(), items, todos.all(), id, parent, move.index);
            const blockers = plan.blockers;

            if (blockers === undefined) return plan.before !== undefined;

            return treeRows(items.map(todo => todo.id === id ? { ...todo, blockers } : todo)).find(row => row.todo.id === id)?.parent === parent;
          },
        }}>
        <div role="tree" aria-label={copy.todos}>
        {renderChildren(null)}
        </div>
        </Sortable.Root>
        </>; }}</OwnerGroups>
      </Show>
      <HomePicker replacement={() => rowOf(moving())} target={moving} offers={homeOffers} choose={(id, home) => void moveHome(id, home)} close={stopMoving} />
      <OwnerPicker replacement={() => rowOf(picking())} label={id => copy.ownersFor(id ?? "")} target={picking} offers={offers} choose={(id, owner) => void assign(id, owner)} close={stopPicking} newWorkstream={id => setChoosing(now => now?.kind === "owner" ? { kind: "name", id, focus: captureFocus(true) } : now)} />
      <NewWorkstream target={naming} returnTo={rowButtonOf} done={(id, made, focus = captureFocus()) => {
        const now = choosing();

        if (now?.kind !== "name" || now.id !== id) return;

        setChoosing(null);

        // U3743, U138: the Todo is the new Door's, so its row is found again once `todo.updated` has refetched it.
        if (made) {
          setRevealed("unassigned");
          setRegrouped({ id, owner: { kind: "agent", id: made.id, parent: null }, focus });
        } else queueFocus(() => rowButtonOf(id)?.focus());
      }} />
      <Show when={typing() ? creationHome() ?? connected.project.path : null} keyed>{_home => field()}</Show>
      <Show when={foldedDone().length > 0}>
        <div class="shelf-list">
        <Show when={unfolded()}>
          <div class="todo-done-fold todo-group-content" data-state="open">
            <div class="todo-done-content">
            <For each={foldedDone().filter((todo) => !finishingRow(todo))}>
              {(todo) => (
                <OpenRow
                  copyWith={registerCopy(todo.id)}
                  todo={todo}
                  motion={finishing.row(todo.id)}
                  onMotionEnd={() => finishing.rowEnded(todo.id)}
                  known={todos.byId()}
                  onOpen={show}
                  onToggle={toggle}
                  failWith={(show, message, rename) => pickFails.set(untrack(() => todo.id), { show, message, rename })}
                  selected={shown()?.id === todo.id}
                  pressed={selection.isSelected(todo.id)}
                  selectionActive={selection.selected().length > 0}
                  onPick={(picked, event) => !bulk.pending() && selection.click(picked.id, event)}
                  onSelectionKey={selectionKey}
                  registerRow={(id, row) => {
                    selection.register(id, row);

                    rowRef(id, row);
                  }}
                />
              )}
            </For>
            </div>
          </div>
        </Show>
          <ShelfRow glyph={<KindGlyph kind="done" decorative />} class="todo-inset row-wash-inert">
            <div class="shelf-done-line">
              <span class="todo-done-toggle" data-fold>
                <RowButton hang={false} onClick={() => setUnfolded(!unfolded())}><span class="shelf-title">{foldedDone().filter(todo => !finishingRow(todo)).length}{copy.doneCount}</span></RowButton>
              </span>
              <button data-button="quiet" type="button" onClick={() => bulk.ask(true)}>{copy.clearDone}</button>
            </div>
          </ShelfRow>

        </div>
      </Show>
      <Show when={triage.on()}>
        <p class="triage-hints" aria-label={copy.triageKeys}>
          <For each={[...(open().length > 0 ? QUIET_KEYS.map(name => CHORDS[name]) : []), { ...CHORDS["help.open"], what: copy.triageMore }]}>{row =>
            <span class="triage-hint"><KeyChip keys={row.keys} />{" "}{row.what}</span>}</For>
        </p>
      </Show>
      <bulk.Bar />
    </section>
  );
};
