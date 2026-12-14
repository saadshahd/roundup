import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, createSignal, createStore, onCleanup, reconcile, untrack, type Accessor } from "solid-js";
import { blockerGraph } from "./todoView";
import { copy } from "./copy";
import type { Handed } from "@contracts/todo/Handed";
import type { Todo } from "@contracts/todo/Todo";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";
import type { Actor } from "@contracts/Actor";
import { outcomeOf } from "../app/seam";
import { logFailure } from "../app/log";

/** U5172a: a change of a Todo that the Daemon has not answered. `base` is the value before it, so a read that still holds `base` leaves it pending and one that holds another value than `asked` contradicts it. A reorder holds the ids of the whole list in order. */
export type TodoChange =
  | { kind: "home"; asked: string | null; base: string | null }
  | { kind: "owner"; asked: Actor | null; base: Actor | null }
  | { kind: "reorder"; asked: readonly number[]; base: readonly number[] };

/** U5172a: the order that `todo.reorder` of `id` before `before` asks for (null puts it last). */
export const reorderChange = (all: readonly TodoRow[], id: number, before: number | null): TodoChange => {
  const base = all.map(todo => todo.id);
  const others = base.filter(other => other !== id);
  const at = before === null ? -1 : others.indexOf(before);

  return { kind: "reorder", base, asked: at < 0 ? [...others, id] : [...others.slice(0, at), id, ...others.slice(at)] };
};

type Value = string | Actor | readonly number[] | null;

/** What `change` reads in `list` for Todo `id`, or undefined when the list does not hold the Todo. */
const valueOf = (list: readonly TodoRow[], id: number, change: TodoChange): Value | undefined => {
  const todo = list.find(each => each.id === id);

  return todo === undefined ? undefined : change.kind === "reorder" ? list.map(each => each.id) : change.kind === "home" ? todo.home : todo.owner;
};

const same = (left: Value, right: Value): boolean => JSON.stringify(left) === JSON.stringify(right);

export type TodosState = {
  /** Original Project path whose list supplied these identities. */
  project: string;
  reload: () => Promise<void>;
  /** The Project's Todos as `todo.list` last answered. */
  all: Accessor<readonly TodoRow[]>;
  /** Visible Capture feedback, excluded from all item actions until acknowledged. U5991f: a row stands down once the list holds the Todo it stands for, so no frame shows both. */
  pending: Accessor<readonly TodoRow[]>;
  /** Every Todo by id, rebuilt once per change of the list, so a row finds its blockers without scanning. */
  byId: Accessor<ReadonlyMap<number, TodoRow>>;
  /** One adjacency derivation shared by both menus and successive Drawer selections. */
  blockerGraph: Accessor<ReturnType<typeof blockerGraph>>;
  /** Accepted Project Hand-offs in Change.seq order; null means pending/failed, [] means none. */
  handed: Accessor<readonly Handed[] | null>;
  /** Cause of the unavailable Hand-off read, cleared by its next successful refresh. */
  handedFailure: Accessor<string | null>;
  /** The message of the last failed `todo.list`, until a later one succeeds. */
  failure: Accessor<string | null>;
  /** Shows `todo` as a row until the returned call removes it: a create's optimistic row (U3714), which the Daemon's reply confirms or U3715 removes. */
  show: (todo: TodoRow) => () => void;
  /** Hides rows of the Todos with `ids` until `unhide` returns them: a bulk delete's rows leave in the frame of the click, and the Daemon's readback confirms. */
  hide: (ids: readonly number[]) => void;
  unhide: (ids: readonly number[]) => void;
  /** Counts shown rows: each is a cue to open the Unassigned group, where the filed Todo lands. */
  revealed: Accessor<number>;
  /** True once the first `todo.list` has answered, so U38's empty line never flashes before it. */
  isLoaded: Accessor<boolean>;
  /** U5172a: the change asked of Todo `id` that the Daemon has not confirmed, or `null`; its row shows the asked value, marked busy. */
  pendingOf: (id: number) => TodoChange | null;
  /** U5172a: runs a change of Todo `id`; a refusal returns its message, an unanswered call keeps `change` shown as pending until an Event or a re-read settles it, and an applied one returns null. */
  ask: (id: number, change: TodoChange, call: () => Promise<object | null>) => Promise<string | null>;
  /** U5172a: registers what shows the one failure line when a read contradicts a pending change. */
  onContradicted: (show: (id: number, message: string) => void) => () => void;
};

/** One Daemon read: the failure of the newest read, whether it is still out, and `answered` for when it has. A reply that a newer read superseded is dropped, and a read asked in the same microtask as one it started is dropped too. */
const createRead = <Reply>(read: () => Promise<Reply>, land: (reply: Reply) => void) => {
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<Error | undefined>(undefined);
  let newest: Promise<Reply> | undefined;
  let answer: Promise<void> = Promise.resolve();
  let scheduled = false;

  const start = () => {
    scheduled = true;
    queueMicrotask(() => { scheduled = false; });
    const call = read();
    newest = call;
    answer = call.then(reply => {
      if (newest !== call) return;
      land(reply);
      setError(undefined);
      setLoading(false);
    }, thrown => {
      if (newest !== call) return;

      if (!(thrown instanceof Error)) throw thrown;
      setError(thrown);
      setLoading(false);
    });
  };

  start();

  return {
    loading,
    error,
    refetch: () => {
      if (scheduled) return;
      setLoading(true);
      start();
    },
    answered: async () => {
      let seen: Promise<void>;

      do {
        seen = answer;
        await seen;
      } while (seen !== answer);
    },
  };
};

const rowOf = ({ body: _body, ...row }: Todo): TodoRow => row;

/** Subscribes before its first fetch, so no Event between the two is lost. */
export const createTodosState = (app: AppSeam, events: Events, project: string): TodosState => {
  // A reconcile keeps the array, so the signal, not the store, tells an observer of the whole list that a reply landed.
  const [store, setStore] = createStore<{ rows: TodoRow[] }>({ rows: [] });
  const [rows, setRows] = createSignal<TodoRow[] | undefined>(undefined, { equals: false });
  const [facts, setFacts] = createSignal<readonly Handed[] | undefined>(undefined);

  const list = createRead(() => app.rpc("todo.list", null), reply => {
    setStore(draft => { reconcile(reply, "id")(draft.rows); });
    setRows(() => store.rows);
  });

  // U7708d: the Project's first list asks the Daemon once to read the PRs of the open linked Todos; a Project with none asks nothing.
  let swept = false;

  createEffect(() => rows()?.some(todo => !todo.done && todo.pr !== null), (linked) => {
    if (swept || linked === undefined) return;
    swept = true;

    if (linked) void app.rpc("todo.checkPrs", null).then(undefined, error => logFailure(copy.checkPrsLog, error));
  });

  const handedRead = createRead(() => app.rpc("todo.listHanded", null), reply => { setFacts(() => reply); });
  const [waiting, setWaiting] = createSignal(false);
  const shelf = () => rows() ?? [];
  const isLoaded = () => rows() !== undefined;
  const failure = () => list.error()?.message ?? null;
  // Unknown Hand-offs never hold the ordinary list behind an additional read.
  const handed = () => waiting() || list.loading() || list.error() || handedRead.loading() || handedRead.error() ? null : facts() ?? null;
  const handedFailure = () => handedRead.error()?.message ?? null;

  const [asked, setAsked] = createSignal<Readonly<Record<number, TodoChange>>>({});

  /** U5172a: a change stays pending while the list still holds its base; a list that holds another value contradicts it. */
  const pendingOf = (id: number): TodoChange | null => {
    const change = asked()[id];
    const value = change && valueOf(shelf(), id, change);

    return change && value !== undefined && same(value, change.base) ? change : null;
  };

  const contradicted = new Set<(id: number, message: string) => void>();

  // A read that moved a Todo off its base settles the change, so the entry goes once it is judged and a later read cannot revive it.
  createEffect(() => {
    const settledIds: number[] = [];
    const contradictedIds: number[] = [];

    for (const [key, change] of Object.entries(asked())) {
      const value = valueOf(shelf(), Number(key), change);

      if (value === undefined || same(value, change.base)) continue;
      settledIds.push(Number(key));

      if (!same(value, change.asked)) contradictedIds.push(Number(key));
    }

    return { settledIds, contradictedIds };
  }, ({ settledIds, contradictedIds }) => {
    for (const id of contradictedIds) untrack(() => contradicted.forEach(show => show(id, copy.changeDidNotApply)));

    if (settledIds.length) setAsked(each => Object.fromEntries(Object.entries(each).filter(([key]) => !settledIds.includes(Number(key)))));
  });

  const patching = new Set<Promise<void>>();

  // A read asked while this one waits is waited for too.
  const settled = async () => {
    do await Promise.all([list.answered(), handedRead.answered(), ...patching]);
    while (patching.size > 0);
  };

  // `createRead` drops a refetch asked in the same microtask as one it started, so a burst waits one microtask and shares one read that starts after the last of them.
  const reload = async () => {
    setWaiting(true);
    await Promise.resolve();
    list.refetch();
    handedRead.refetch();
    setWaiting(false);
    await settled();
  };

  const named = new Set<number>();

  // RE8934a: a push reads the one Todo it names. A new Todo goes last, as the Daemon places it; a Todo the list does not hold otherwise, or a failed read, leaves the order to the Daemon: one `todo.list`.
  const patch = (id: number, created: boolean) => {
    if (named.has(id)) return;

    named.add(id);

    const patched = (async () => {
      await Promise.resolve();
      named.delete(id);
      // A list read already asked may answer after this row's read; it answers first, so it never overwrites the newer row.
      await list.answered();

      // `reload` waits for every patch, so a patch that falls back to it leaves the set first or it would wait on itself.
      const fallback = () => {
        patching.delete(patched);

        return reload();
      };

      try {
        const row = rowOf(await app.rpc("todo.get", { id }));

        if (!created && !untrack(() => store.rows.some(todo => todo.id === id))) return await fallback();

        setStore(draft => {
          const current = draft.rows.find(todo => todo.id === id);

          const flipped = current !== undefined && current.done !== row.done;

          if (current) reconcile(row, "id")(current);
          else draft.rows.push(row);

          // The Daemon names no Todo whose blocker finished or reopened, so `blocked` is derived here as it derives it.
          if (flipped) for (const todo of draft.rows) if (todo.blockers.includes(id)) todo.blocked = todo.blockers.some(blocker => draft.rows.some(other => other.id === blocker && !other.done));
        });
        setRows(() => store.rows);
        handedRead.refetch();
      } catch {
        await fallback();
      }
    })();

    patching.add(patched);
    void patched.finally(() => patching.delete(patched));
  };

  onCleanup(
    events.subscribe((event) => untrack(() => {
      if (event.name === "todo.deleted") {
        setStore(draft => { reconcile(draft.rows.filter(todo => todo.id !== event.data.id), "id")(draft.rows); });
        setRows(() => store.rows);
        handedRead.refetch();
      } else if (event.name === "todo.created" || event.name === "todo.updated" || event.name === "todo.restored" || event.name === "todo.unblocked") {
        patch(event.data.id, event.name === "todo.created");
      }
    })),
  );

  const [shown, setShown] = createSignal<readonly { todo: TodoRow; known: ReadonlySet<number> }[]>([]);

  // U5991f: a shown row stands for the first Todo of its title and Owner that the list gained since it was shown.
  const pending = createMemo((): readonly TodoRow[] => {
    const claimed = new Set<number>();

    return shown().filter(({ todo, known }) => {
      const arrived = shelf().find(each => !known.has(each.id) && !claimed.has(each.id) && each.title === todo.title && same(each.owner, todo.owner));

      if (arrived) claimed.add(arrived.id);

      return !arrived;
    }).map(({ todo }) => todo);
  });

  const [revealed, setRevealed] = createSignal(0);

  const show = (todo: TodoRow) => {
    setRevealed((count) => count + 1);
    const row = { todo, known: new Set(untrack(shelf).map(each => each.id)) };

    setShown((rows) => [...rows, row]);

    return () => setShown((rows) => rows.filter((each) => each !== row));
  };

  const [hidden, setHidden] = createSignal<ReadonlySet<number>>(new Set(), { ownedWrite: true });
  const hide: TodosState["hide"] = ids => setHidden(set => new Set([...set, ...ids]));
  const unhide: TodosState["unhide"] = ids => setHidden(set => new Set([...set].filter(id => !ids.includes(id))));

  const all = createMemo((): readonly TodoRow[] => {
    let todos: readonly TodoRow[] = hidden().size === 0 ? shelf() : shelf().filter(todo => !hidden().has(todo.id));

    for (const key of Object.keys(asked())) {
      const id = Number(key);
      const change = pendingOf(id);

      if (!change) continue;

      if (change.kind === "reorder") {
        const index = new Map(change.asked.map((each, at) => [each, at]));

        todos = [...todos].sort((left, right) => (index.get(left.id) ?? Infinity) - (index.get(right.id) ?? Infinity));
      } else todos = todos.map(todo => todo.id !== id ? todo : change.kind === "home" ? { ...todo, home: change.asked } : { ...todo, owner: change.asked });
    }

    return todos;
  });

  const graph = createMemo(() => blockerGraph(all()));
  const byId = createMemo(() => new Map(all().map((todo) => [todo.id, todo])));

  // One await like `failureOf`, so a caller resumes in the tick it did before (U3720's reveal races the refetch).
  const ask: TodosState["ask"] = async (id, change, call) => {
    try {
      await call();
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      if (outcomeOf(thrown) === "failed") return plainFailure(thrown);
      setAsked(each => ({ ...each, [id]: change }));
    }

    return null;
  };

  const listen: TodosState["onContradicted"] = show => {
    contradicted.add(show);

    return () => contradicted.delete(show);
  };

  return { project, hide, unhide, pendingOf, ask, onContradicted: listen, reload, all, pending, show, revealed, byId, blockerGraph: graph, handed, handedFailure, failure, isLoaded };
};
