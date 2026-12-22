import { createEffect, createMemo, createSignal, untrack, type Accessor } from "solid-js";
import { rowTopology, type NestedRow } from "./todoView";

export const groupFacts = (topology: ReturnType<typeof rowTopology>) => {
  const { rows, end } = topology;
  const done = [0];
  const nextOpen: (number | null)[] = Array(rows.length + 1).fill(null);
  rows.forEach(row => done.push(done.at(-1)! + Number(row.todo.done)));

  for (let at = rows.length - 1; at >= 0; at--) nextOpen[at] = rows[at]!.todo.done ? nextOpen[at + 1]! : at;
  const groups = new Map<number, { start: number; end: number; total: number; done: number; first: number | null }>();
  rows.forEach((row, at) => {
    const stop = end[at]!;

    if (stop === at + 1) return;
    const first = nextOpen[at + 1];
    groups.set(row.todo.id, { start: at + 1, end: stop, total: stop - at - 1, done: done[stop]! - done[at + 1]!, first: first != null && first < stop ? first : null });
  });

  return groups;
};

type Groups = ReturnType<typeof groupFacts>;

type Group = NonNullable<ReturnType<Groups["get"]>>;

const holding = (rows: readonly NestedRow[], matches: (row: NestedRow) => boolean) => {
  const counts = [0];
  rows.forEach(row => counts.push(counts.at(-1)! + Number(matches(row))));

  return ({ start, end }: Group) => counts[end]! !== counts[start]!;
};

const advanced = (groups: Groups, listed: Groups, changed: (group: Group) => boolean) => [...groups].flatMap(([id, members]) => {
  const previous = listed.get(id);

  if (!previous || !changed(members) || previous.done * members.total === members.done * previous.total) return [];

  return [{ id, flipped: (previous.done === previous.total) !== (members.done === members.total) }];
});

const successorsOf = (topology: ReturnType<typeof rowTopology>, groups: Groups, groupOf: (id: number) => string, closed: ReadonlySet<number>, revealed: ReadonlySet<number>, wasBlocked: ReadonlyMap<number, boolean>) => {
  const { rows, index } = topology;
  const visibleOwners = new Set([...revealed].map(groupOf));
  const lastByOwner = new Map<string, number>();

  for (const id of closed) {
    const owner = groupOf(id);
    const at = index.get(id)!;

    if (visibleOwners.has(owner)) lastByOwner.set(owner, Math.max(lastByOwner.get(owner) ?? -1, at));
  }

  const successors: number[] = [];
  rows.forEach((row, at) => {
    const owner = groupOf(row.todo.id);
    const last = lastByOwner.get(owner);

    if (last === undefined || at <= last) return;
    const group = groups.get(row.todo.id);
    const first = group?.first == null ? undefined : rows[group.first];

    if (group && first && wasBlocked.get(first.todo.id) === true && !first.todo.blocked && group.done !== group.total) {
      successors.push(row.todo.id);
      lastByOwner.delete(owner);
    }
  });

  return successors;
};

type Accepted = { rows: readonly NestedRow[]; done: Map<number, boolean>; blocked: Map<number, boolean> };

export type DependencyGroupRetention = {
  topology: ReturnType<typeof rowTopology>;
  groups: ReturnType<typeof groupFacts>;
  listed: ReturnType<typeof groupFacts>;
  visibility: Uint32Array;
  before: { key: string; done: Map<number, boolean>; blocked: Map<number, boolean> } | null;
  accepted: Accepted;
  choices: ReadonlyMap<string, boolean>;
  pending: { close: number[]; open: number[]; blocked: ReadonlyMap<number, boolean> };
  bars: ReadonlySet<number>;
  strikes: ReadonlySet<number>;
};

const choices = new WeakMap<object, Map<string, boolean>>();

const slot = (key: string, id: number) => `${key}\u0000${id}`;

const shownAt = (bits: Uint32Array, at: number) => at < 0 || ((bits[at >>> 5] ?? 0) >>> (at & 31) & 1) === 1;

const show = (bits: Uint32Array, at: number) => void (bits[at >>> 5] = (bits[at >>> 5] ?? 0) | (1 << (at & 31)));

export const createDependencyGroups = (input: {
  project: object;
  key: Accessor<string>;
  loaded: Accessor<boolean>;
  rows: Accessor<readonly NestedRow[]>;
  playing: Accessor<boolean>;
  reduced: Accessor<boolean>;
  shown: (id: number) => boolean;
  group: (id: number) => string;
  focusAfterClose: (ids: ReadonlySet<number>) => void;
  observe?: (retained: DependencyGroupRetention) => void;
}) => {
  const disclosed = choices.get(input.project) ?? new Map<string, boolean>();
  choices.set(input.project, disclosed);
  const [revision, setRevision] = createSignal(0);
  const [strikes, setStrikes] = createSignal<ReadonlySet<number>>(new Set());
  const [bars, setBars] = createSignal<ReadonlySet<number>>(new Set());
  const [moving, setMoving] = createSignal(false);
  const [pending, setPending] = createSignal<{ close: number[]; open: number[]; blocked: ReadonlyMap<number, boolean> }>({ close: [], open: [], blocked: new Map<number, boolean>() });

  const topology = createMemo(() => rowTopology(input.rows()));
  const groups = createMemo(() => groupFacts(topology()));
  const [listedGroups, setListedGroups] = createSignal<ReturnType<typeof groupFacts>>(untrack(groups));

  const complete = (id: number) => {
    const facts = groups().get(id);

    return !!facts && facts.done === facts.total;
  };

  const expanded = (id: number): boolean => {
    revision();

    return disclosed.get(slot(input.key(), id)) ?? !complete(id);
  };

  const setExpanded = (id: number, value: boolean) => {
    setMoving(true);
    disclosed.set(slot(input.key(), id), value);
    setRevision(value => value + 1);
  };

  const visibility = createMemo(() => {
    const { rows, parent } = topology();
    const result = new Uint32Array((rows.length + 31) >>> 5);
    rows.forEach((_row, at) => {
      const above = parent[at];

      if (above == null || (shownAt(result, above) && expanded(rows[above]!.todo.id))) show(result, at);
    });

    return result;
  });

  const visible = (id: number) => shownAt(visibility(), topology().index.get(id) ?? -1);

  createEffect(() => {
    const current = bars();

    return [current, [...current].filter(id => input.shown(id) && visible(id))] as const;
  }, ([current, visibleBars]) => {
    if (visibleBars.length !== current.size) setBars(new Set(visibleBars));
  });

  let before: { key: string; done: Map<number, boolean>; blocked: Map<number, boolean> } | null = null;

  const accepted = createMemo(() => {
    const rows = input.rows();

    return { rows, done: new Map(rows.map(row => [row.todo.id, row.todo.done])), blocked: new Map(rows.map(row => [row.todo.id, row.todo.blocked])) };
  });

  createEffect(() => [input.loaded(), input.key(), accepted()] as const, ([loaded, key, facts]) => untrack(() => {
    const { rows, done, blocked } = facts;
    const was = before;
    before = loaded ? { key, done, blocked } : null;

    for (const id of groups().keys()) if (!disclosed.has(slot(key, id))) disclosed.set(slot(key, id), !complete(id));

    if (!loaded || !was || key !== was.key) {
      if (was) for (const id of pending().close) {
        const members = listedGroups().get(id);

        if (members && members.done === members.total) disclosed.set(slot(was.key, id), false);
      }

      setStrikes(new Set<number>());
      setBars(new Set<number>());
      setMoving(false);
      setPending({ close: [], open: [], blocked: new Map<number, boolean>() });
      setListedGroups(groups());

      return;
    }

    const playing = new Set(bars());
    const changedTitles = new Set([...strikes()].filter(id => groups().has(id)));

    const changed = holding(rows, row => {
      const previous = was.done.get(row.todo.id);

      return previous !== undefined && previous !== row.todo.done && visible(row.todo.id);
    });

    const openBefore = holding(rows, row => was.done.get(row.todo.id) === false);

    for (const { id, flipped } of advanced(groups(), listedGroups(), changed)) {
      if (input.reduced() || !input.shown(id) || !visible(id)) continue;
      playing.add(id);

      if (flipped) changedTitles.add(id);
    }

    setBars(playing);
    setStrikes(changedTitles);

    const closed = [...groups()].filter(([id, members]) => complete(id) && openBefore(members));
    const shown = closed.filter(([id]) => input.shown(id) && untrack(() => expanded(id) && visible(id)));

    if (!closed.length) {
      setPending(request => ({ close: request.close.filter(id => groups().has(id)), open: request.open.filter(id => groups().has(id)), blocked: request.blocked }));
      setListedGroups(groups());

      return;
    }

    for (const [id] of shown) setExpanded(id, true);

    const shownIds = new Set(shown.map(([id]) => id));

    for (const [id] of closed) if (!shownIds.has(id)) setExpanded(id, false);

    const history = pending();
    const baseline = history.close.length > 0 ? history.blocked : was.blocked;
    const retained = history.close.filter(id => groups().has(id));
    const successors = successorsOf(topology(), groups(), id => input.group(id), new Set([...retained, ...closed.map(([id]) => id)]), new Set([...retained, ...shown.map(([id]) => id)]), baseline);

    setPending({ close: [...new Set([...pending().close.filter(id => groups().has(id)), ...shown.map(([id]) => id)])], open: successors, blocked: baseline });
    setListedGroups(groups());
  }));

  createEffect(() => input.reduced() && bars().size > 0, clear => { if (clear) setBars(new Set<number>()); });

  createEffect(() => input.playing() || bars().size > 0 ? null : pending(), request => untrack(() => {
    if (!request?.close.length) return;
    const closing = request.close.filter(complete);
    const hidden = new Set<number>();
    const ranges = closing.map(id => groups().get(id)!).toSorted((a, b) => a.start - b.start);
    let end = 0;

    for (const range of ranges) {
      for (let at = Math.max(end, range.start); at < range.end; at++) hidden.add(topology().rows[at]!.todo.id);
      end = Math.max(end, range.end);
    }

    input.focusAfterClose(hidden);

    for (const id of closing) setExpanded(id, false);

    if (closing.length > 0) for (const id of request.open) {
      const at = groups().get(id)?.first;
      const first = at == null ? undefined : topology().rows[at];

      if (first && !first.todo.blocked) setExpanded(id, true);
    }

    setPending({ close: [], open: [], blocked: new Map<number, boolean>() });
  }));

  const { observe } = input;

  if (observe) createEffect(() => ({ topology: topology(), groups: groups(), listed: listedGroups(), visibility: visibility(),
    accepted: accepted(), choices: disclosed, pending: pending(), bars: bars(), strikes: strikes() }), retained => { observe({ ...retained, before }); });

  return { groups: listedGroups, complete, expanded, visible, setExpanded, moving,
    bar: (id: number) => bars().has(id),
    strike: (id: number) => strikes().has(id) && bars().has(id),
    barEnded: (id: number) => {
      setStrikes(previous => new Set([...previous].filter(other => other !== id)));
      setBars(previous => new Set([...previous].filter(other => other !== id)));
    },
  };
};
