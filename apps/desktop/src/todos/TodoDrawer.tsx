import { applied, applying, type Applied } from "../app/pending";
import { historyRegion } from "../keys/focus";
import { captureFocus, keepRegionFocus } from "../keys/focus";
import { TodoHeader } from "./TodoHeader";
import { TodoMeta } from "./TodoMeta";
import { copy } from "./copy";
import { createEffect, createMemo, createRoot, createSignal, onCleanup, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Change } from "@contracts/todo/Change";
import type { Todo } from "@contracts/todo/Todo";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { StateMark } from "../ink/StateMark";
import { createLastingMessageToast, createMessageToast } from "../ink/messageToast";
import { TodoComments } from "./TodoComments";
import { TodoRefs } from "./TodoRefs";
import { TodoPr } from "./TodoPr";
import "./drawer.styles.css";
import { useConnectedProject } from "../state/connectedProject";
import { createDraftField } from "../state/draftField";
import { useTodoList } from "./todoList";
import { createOwnerShown } from "./extensionOwners";
import { EditableText, useTodoDraftFailure, todoDraftSchema, blockerSchema, sentFailure } from "./EditableText";
import { doesClearTodoFailure, failureOf } from "../app/failureOf";
import type { TodosState } from "./state";
import { holdingPlace } from "../ui/holdPlace";
import { AfterFirstFrame } from "../ui/AfterFirstFrame";

type DrawerProps = {
  id: number;
  order?: readonly number[];
  /** The list that opened this Drawer keeps its acknowledged deletion available to Undo. */
  region?: string | undefined;
  onNavigate?: (id: number) => void;
  onComment?: (focus: ReturnType<typeof captureFocus>) => void;
  todos: TodosState;
};

/** The current Todo follows list Events; TodoHistory captures and acknowledges this opening's read. A body lives under one id: moving to another Todo remounts it, so nothing it holds outlives the Todo it was made for. */
export const TodoDrawer = (props: DrawerProps) => <Show when={props.id} keyed>{id => {
  const focused = document.activeElement;
  const navigation = focused instanceof HTMLElement && focused.hasAttribute("data-todo-navigation") ? focused.getAttribute("aria-label") : null;

  return <TodoDrawerBody {...props} id={id} navigation={navigation} />;
}}</Show>;

/** U3787h, U8889c: a delete refused while a restore runs is a polite mark in an element the drawer mounts, repeated on each refused press. */
const RestorePending = (props: { refusal: string | null; uncertain: boolean; press: number }) =>
  <div class="todo-delete-feedback"><AfterFirstFrame><StateMark live="polite" press={props.press} text={!props.uncertain && props.refusal ? props.refusal : null} /></AfterFirstFrame></div>;

type Connected = ReturnType<typeof useConnectedProject>;

/** The list carries no body, so the body comes from one read and then from this Todo's own Events. */
const createFullTodo = ({ app, events }: Connected, id: () => number, onFailure: (message: string) => void) => {
  const [full, setFull] = createSignal<Todo | null>(null);

  void failureOf(async () => { const read = await app.rpc("todo.get", { id: id() }); setFull(prior => prior ?? read); }).then(message => { if (message !== null) onFailure(message); });
  onCleanup(events.subscribe(event => { if ((event.name === "todo.created" || event.name === "todo.updated" || event.name === "todo.restored") && event.data.id === id()) setFull(event.data); }));

  return full;
};

const commitField = (app: Connected["app"], id: number, field: "title" | "body") => async (value: string, expected_change: number) => {
  await applied(() => app.rpc("todo.update", { id, title: null, body: null, [field]: value, expected_change }));
};

const blockersAfter = (action: "add" | "remove", blocker: number) => (blockers: number[]) => action === "add"
  ? [...new Set([...blockers, blocker])] : blockers.filter(id => id !== blocker);

const readTodo = (app: Connected["app"], id: number, onFailure: (message: string) => void, onRead: (todo: Todo) => void) => {
  let read: Todo | undefined;

  void failureOf(async () => { read = await app.rpc("todo.get", { id }); }).then(message => {
    if (message !== null) onFailure(message);
    else if (read) onRead(read);
  });
};

const blockerDrafts = (base: Todo, original: Pick<Todo, "title" | "body" | "done" | "blockers">, action: "add" | "remove", blocker: number, expected: number | null, next: (blockers: number[]) => number[]) => {
  const origin = { home: base.home, originalTitle: original.title, originalBody: original.body, originalDone: original.done,
    originalBlockers: original.blockers.map(String), originalChange: expected, action, blocker };

  const waiting = { ...origin, title: original.title, body: original.body, done: original.done,
    blockers: next(original.blockers).map(String), baseBlockers: original.blockers.map(String), expected_change: expected };

  return { origin, waiting };
};

/** `navigation` names the header button that had focus when the body was replaced, so the new body returns focus to it. */
const TodoDrawerBody = (props: DrawerProps & { navigation: string | null }) => {
  const connected = useConnectedProject();
  const { app, drawer, drafts, project, events } = connected, shownOwner = createOwnerShown(connected);
  drafts.validate("todos", todoDraftSchema);

  const [titleFailure, setTitleFailure] = createSignal<string | null>(null);
  let dismissTitle: (() => void) | undefined;
  const [captured, setCaptured] = createSignal<Change>();
  const [failure, setFailure] = createSignal<string | null>(null);
  let openOwner: ((anchor: HTMLButtonElement) => void) | undefined;
  const order = () => props.order ?? props.todos.all().filter(other => other.home === todo()?.home).map(other => other.id);

  const navigate = async (id: number) => {
    if (await attempt(() => app.rpc("todo.get", { id })) !== null) return;

    if (props.onNavigate) { props.onNavigate(id);

 return; }

    const ids = order();
    drawer.open(() => <TodoDrawer id={id} todos={props.todos} order={ids} region={props.region} />, "key", { kind: "todo", project: project.path });
  };

  const [noticeDismissed, setNoticeDismissed] = createSignal(false);
  const [removedByMe, setRemovedByMe] = createSignal(false);
  const [deleting, setDeleting] = createSignal(false);
  const [deleteRefused, setDeleteRefused] = createSignal(0);

  const deletionRefusal = () => !deleteRefused() ? null
    : drafts.undo.uncertain() ? (drafts.undo.ids().length ? copy.todoDeleteUnconfirmed(drafts.undo.ids()) : copy.deleteUnconfirmed)
    : drafts.undo.pending() ? copy.todoRestorePending : null;

  // U6249d F3: a Todo someone else deleted leaves nothing to show, so the Drawer closes; unsaved text kept for it keeps the line that says why.
  const keptText = () => drafts.list().some(draft => draft.destination.surface === "todos" && draft.destination.object === String(props.id));

  const [saved, setSaved] = createSignal(0);
  useTodoDraftFailure(() => String(props.id), () => true, saved);
  const clearFailure = () => { setFailure(null); setTitleFailure(null); setSaved(value => value + 1); };

  onCleanup(events.subscribe(event => {
    if (doesClearTodoFailure(event, props.id)) clearFailure();
  }));

  const attempt = async <Result,>(call: () => Promise<Result>) => {
    const message = await failureOf(call);

    if (message === null) clearFailure();
    else setFailure(message);

    return message;
  };

  const todo = () => props.todos.byId().get(props.id);
  const openedId = untrack(() => props.id);
  const full = createFullTodo(connected, () => openedId, setFailure);

  createEffect(createMemo(() => props.todos.isLoaded() && !todo() && !removedByMe() && !deleting() && !keptText()), gone => {
    if (gone) drawer.close("key");
  });

  let detail: HTMLDivElement | undefined; const holdDetail = holdingPlace();
  let titleRow: HTMLDivElement | undefined;

  const toggle = () => attempt(async () => {
    const focus = captureFocus();
    const focused = document.activeElement === titleRow?.querySelector("input");
    const reopening = props.todos.byId().get(props.id)?.done;
    await (reopening ? applied(() => app.rpc("todo.reopen", { id: props.id })) : applied(() => app.rpc("todo.complete", { id: props.id })));

    const stayed = document.activeElement === titleRow?.querySelector("input") || document.activeElement === document.body;

    if (!reopening && focused && stayed) focus(() => titleRow?.querySelector<HTMLElement>("p[tabindex]")?.focus());
  });

  // Picks run one after another, each from the list the previous one answered: the list state only catches up when the Event arrives.
  const [answered, setAnswered] = createSignal<Todo | null>(null);
  let picks: Promise<unknown> = Promise.resolve();

  // The list state does not refire when only this Todo's fields change, so the cache watches the blockers itself.
  createEffect(createMemo(() => todo()?.blockers.join(",")), () => { setAnswered(null); }, { defer: true });

  const blockerBase = () => answered() ?? todo();

  const changeBlockers = (action: "add" | "remove", blocker: number, target?: TodoRow) => {
    if (target && target.id !== props.id) return readTodo(app, target.id, setFailure, read => startChange(action, blocker, read, true));

    const row = target ?? blockerBase(), body = answered()?.body ?? full()?.body;

    if (row && body !== undefined) startChange(action, blocker, { ...row, body }, target !== undefined);
  };

  const startChange = (action: "add" | "remove", blocker: number, base: Todo, targeted: boolean) => {
    const targetId = base.id, capture = targeted ? undefined : captured(), original = capture?.after ?? base;

    const next = blockersAfter(action, blocker);
    // Each queued choice owns its revision, even while its History read is outstanding.
    const destination = { surface: "todos", object: String(base.id), recipient: `blockers:${crypto.randomUUID()}` };
    const expected = capture?.seq ?? null;

    const { origin, waiting } = blockerDrafts(base, original, action, blocker, expected, next);

    // Each pick owns its field for as long as it runs.
    const [choice, dispose] = createRoot(done => [createDraftField(drafts, destination, blockerSchema), done] as const);
    choice.keep(waiting, null);

    const choose = async () => {
      // A queued add/remove composes with the preceding accepted pick, using one Values/sequence pair.
      let change: Change | undefined;
      const readFailure = await failureOf(async () => { change = (await app.rpc("todo.getHistory", { id: targetId })).changes.at(-1); });

      // Discarding a choice before its read returns never authorizes a later mutation.
      if (!choice.draft()) return;

      // A failed read leaves no change behind.
      if (!change) {
        const unread = new Error(readFailure ?? copy.originalUnverified);
        await choice.send(() => Promise.resolve<Applied<Todo>>({ kind: "refused", error: unread, thrown: unread }));

        return setFailure(unread.message);
      }

      const blockers = next(change.after.blockers);
      const seq = change.seq;

      choice.keep({ ...origin, title: change.after.title, body: change.after.body,
        done: change.after.done, blockers: blockers.map(String), baseBlockers: change.after.blockers.map(String), expected_change: seq }, null);

      let bug: unknown;

      const sent = await choice.send(async () => {
        const reply = await applying(() => app.rpc("todo.setBlockers", { id: targetId, blockers, expected_change: seq }));

        if (reply.kind !== "applied" && !(reply.thrown instanceof Error)) bug = reply.thrown;

        return reply;
      });

      // A throw that is no Error is a bug: the queue reports it.
      if (bug !== undefined) throw bug;

      if (sent.kind === "skipped") return;

      if (sent.kind !== "applied") return setFailure(sentFailure(sent));

      if (targetId === props.id) setAnswered(sent.result);
      clearFailure();
    };

    const pick = () => choose().finally(dispose);

    // A bug that rejects one pick is reported, and the picks behind it still run.
    picks = picks.then(pick, (bug) => {
      reportError(bug);

      return pick();
    });
  };

  const remove = () => {
    if (deleting()) return;

    if (drafts.undo.pending() || drafts.undo.uncertain()) { setDeleteRefused(count => count + 1);

 return; }

    setDeleteRefused(0);
    const id = props.id;
    const opening = drawer.content();
    const focus = captureFocus();
    setDeleting(true);
    void drafts.undo.remove([id], `todo:${id}`, { [id]: todo()?.title ?? "" }).then(async removed => {
      if (removed) { setRemovedByMe(true);
 await props.todos.reload();

 if (drawer.content() === opening) {
   // Readback can remove the focused action; keep the Drawer owning its return.
   if (document.activeElement === document.body) focus(() => detail?.focus({ preventScroll: true }));
   drawer.close("key");

   if (props.region) drafts.undo.handoff(`todo:${id}`, props.region);
   queueMicrotask(() => drafts.undo.handoff(`todo:${id}`, historyRegion(document.activeElement)));
   void keepRegionFocus(props.todos.reload, ".todo-row-button");
 } }
      else if (!drafts.undo.uncertain()) setFailure(drafts.undo.failure());
      setDeleting(false);
    });
  };

  // U7310d: a failed change, an unconfirmed delete and a failed title save show as toasts; each refused press repeats the refusal.
  const refusalPress = <Show when={deleteRefused()} keyed>{press => <span>{press > 0 && deletionRefusal()}</span>}</Show>;
  createMessageToast({ started: true, dismiss: () => { setDeleteRefused(0); setFailure(null); }, get message() { return deletionRefusal() && drafts.undo.uncertain() ? deletionRefusal() : failure(); },
    get content() { return deletionRefusal() && drafts.undo.uncertain() ? refusalPress : undefined; }, get recover() { return deletionRefusal() && drafts.undo.uncertain() ? { run: () => drafts.undo.retryDelete(), label: copy.todoDeleteRetry } : undefined; } });
  createLastingMessageToast({ started: true, notice: true, get message() { return props.todos.isLoaded() && !todo() && !removedByMe() && !deleting() && !noticeDismissed() ? copy.todoDeleted(props.id) : null; }, dismiss: () => setNoticeDismissed(true) });
  createMessageToast({ started: true, get message() { return titleFailure(); }, dismiss: () => dismissTitle?.() });

  return (
    <>
      <div class="todo-detail" tabindex={-1} ref={element => { detail = element; holdDetail(element); }} data-history-region={`todo:${props.id}`}>
        <Show when={todo()}>{current => <TodoHeader navigation={props.navigation} todo={current()} order={order()} navigate={navigate} remove={remove} deleting={deleting()} fail={setFailure} registerOwner={open => { openOwner = open; }} />}</Show>
        <RestorePending refusal={deletionRefusal()} uncertain={drafts.undo.uncertain()} press={deleteRefused()} />
          <Show
            when={todo()}
          >
            {row => (
              <>
                <div class="todo-detail-title" ref={(element) => { titleRow = element; }}>
                  <Show when={full()} fallback={<div class="todo-editable"><p class="todo-title-fallback">{row().title}</p></div>}>{current => (
                    <EditableText todo={current()} captured={captured} saved={saved} onSaved={clearFailure} name="title" multiline={false}
                      onFailure={(message, dismiss) => { setTitleFailure(message); dismissTitle = dismiss; }}
                      commit={commitField(app, openedId, "title")}
                    />
                  )}</Show>
                </div>
                <TodoMeta todo={{ ...row(), blockers: (answered() ?? row()).blockers }} graph={props.todos.blockerGraph()} toggle={toggle} change={changeBlockers}
                  {...shownOwner(row().owner)}
                  assign={anchor => openOwner?.(anchor)} fail={setFailure} />
                <Show when={full()}>{current => (
                  <div class="todo-detail-body">
                    <EditableText todo={current()} captured={captured} saved={saved} onSaved={clearFailure} name="body" multiline
                      commit={commitField(app, openedId, "body")}
                      latest={() => app.rpc("todo.getHistory", { id: props.id }).then(history => history.changes.at(-1)?.seq ?? null)}
                    />
                  </div>
                )}</Show>
                <AfterFirstFrame><TodoPr id={props.id} pr={row().pr} done={row().done} onSaved={clearFailure} /><TodoRefs id={props.id} saved={saved} onSaved={clearFailure} />
                  <TodoComments id={props.id} saved={saved} onSaved={clearFailure} onSent={props.onComment} onCapture={setCaptured} /></AfterFirstFrame>
              </>
            )}
          </Show>
      </div>


    </>
  );
};


/** The Todo's Drawer with the shared list the Shelf reads (U15); it lives while the Drawer does. */
export const TodoHost = (props: { id: number }) => {
  const todos = useTodoList();

  return <TodoDrawer id={props.id} todos={todos} />;
};
