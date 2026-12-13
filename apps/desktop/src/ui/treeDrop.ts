export type TreeRow = { id: string; parent: string | null };

export type SortableDrop = { parent: string | null; index: number; depth: number };

export type DepthRow = TreeRow & { depth: number };

export const withDepth = (rows: readonly TreeRow[]): DepthRow[] => {
  const depths = new Map<string, number>();

  return rows.map((row) => {
    const depth = row.parent === null ? 0 : (depths.get(row.parent) ?? -1) + 1;

    depths.set(row.id, depth);

    return { ...row, depth };
  });
};

export type DropRules = {
  nests: (id: string) => boolean;
  takes?: ((id: string, parent: string | null) => boolean) | undefined;
};

export const remainingRows = (rows: readonly DepthRow[], dragged: string): DepthRow[] => {
  const moving = new Set([dragged]);

  for (const row of rows) if (row.parent !== null && moving.has(row.parent)) moving.add(row.id);

  return rows.filter((row) => !moving.has(row.id));
};

type DepthRange = { min: number; max: number };

export const depthsAt = (rows: readonly DepthRow[], nests: (id: string) => boolean, slot: number): DepthRange => {
  const above = rows[slot - 1];
  const below = rows[slot];

  if (!above) return { min: 0, max: 0 };

  if (below && below.depth > above.depth) return { min: above.depth + 1, max: above.depth + 1 };

  return { min: below?.depth ?? 0, max: above.depth + (nests(above.id) ? 1 : 0) };
};

const parentAt = (rows: readonly DepthRow[], slot: number, depth: number): string | null => {
  const above = rows[slot - 1];

  if (!above) return null;

  if (depth > above.depth) return above.id;

  return rows.slice(0, slot).findLast((row) => row.depth === depth)?.parent ?? null;
};

export const legalDepths = (rows: readonly DepthRow[], tree: DropRules, dragged: string, slot: number): number[] => {
  const { min, max } = depthsAt(rows, tree.nests, slot);
  const depths: number[] = [];

  for (let depth = min; depth <= max; depth++) if (!tree.takes || tree.takes(dragged, parentAt(rows, slot, depth))) depths.push(depth);

  return depths;
};

export const nearestDepth = (depths: readonly number[], wanted: number): number => depths.reduce((best, depth) => Math.abs(depth - wanted) < Math.abs(best - wanted) ? depth : best, depths[0]!);

export const legalSlot = (rows: readonly DepthRow[], tree: DropRules, dragged: string, slot: number, toward: number): number => {
  const gaps = Array.from({ length: rows.length + 1 }, (_, gap) => gap)
    .sort((a, b) => (toward === 0 ? 0 : Number((a - slot) * toward < 0) - Number((b - slot) * toward < 0)) || Math.abs(a - slot) - Math.abs(b - slot) || a - b);

  return gaps.find((gap) => legalDepths(rows, tree, dragged, gap).length > 0) ?? 0;
};

export const legalGaps = (tree: readonly TreeRow[], rules: DropRules, dragged: string): boolean[] => {
  const rows = withDepth(tree);
  const remaining = remainingRows(rows, dragged);
  const kept = new Set(remaining.map((row) => row.id));
  const others = rows.filter((row) => row.id !== dragged);
  const ok: boolean[] = [];
  let gap = 0;

  for (let at = 0; at <= others.length; at++) {
    ok.push(legalDepths(remaining, rules, dragged, gap).length > 0);

    if (others[at] && kept.has(others[at]!.id)) gap++;
  }

  return ok;
};

export const dropAt = (rows: readonly DepthRow[], nests: (id: string) => boolean, slot: number, depth: number): SortableDrop => {
  const above = rows[slot - 1];

  if (!above) return { parent: null, index: 0, depth: 0 };

  const { min, max } = depthsAt(rows, nests, slot);
  const wanted = Math.min(Math.max(depth, min), max);

  if (wanted > above.depth) return { parent: above.id, index: 0, depth: wanted };

  const anchor = rows.slice(0, slot).findLast((row) => row.depth === wanted);

  if (!anchor) throw new Error(`no row at depth ${wanted} above gap ${slot}`);

  const siblings = rows.filter((row) => row.parent === anchor.parent);

  return { parent: anchor.parent, index: siblings.findIndex((row) => row.id === anchor.id) + 1, depth: wanted };
};

export const gapAt = (tree: readonly TreeRow[], dragged: string, index: number) => {
  const rows = withDepth(tree);
  const remaining = remainingRows(rows, dragged);
  const remainingIds = new Set(remaining.map((row) => row.id));
  const slot = rows.filter((row) => row.id !== dragged).slice(0, index).filter((row) => remainingIds.has(row.id)).length;
  const own = rows.find((row) => row.id === dragged);

  if (!own) throw new Error(`no row ${dragged}`);

  return { rows, remaining, slot, own };
};

export const isInPlace = (rows: readonly DepthRow[], dragged: string, drop: SortableDrop): boolean => {
  const row = rows.find((each) => each.id === dragged);

  if (!row) throw new Error(`no row ${dragged}`);

  return row.parent === drop.parent && rows.filter((each) => each.parent === row.parent).findIndex((each) => each.id === dragged) === drop.index;
};

const DEPTH_BAND_SHARE = 0.25;

const DEPTH_BAND_MIN_PX = 4;

const DEPTH_EDGE_PX = 3;

export type DepthStep = { level: number; down: number; up: number };

export const depthSteps = (grab: number, indent: number, lo: number, hi: number, box: { left: number; right: number }): DepthStep[] => {
  const width = (room: number, levels: number) => Math.max(1, Math.min(indent, room / (levels - 0.25)));
  const deeper = hi > 0 ? width(box.right - DEPTH_EDGE_PX - grab, hi) : indent;
  const shallower = lo < 0 ? width(grab - box.left - DEPTH_EDGE_PX, -lo) : indent;
  const band = (size: number) => 2 * Math.max(DEPTH_BAND_SHARE * size, DEPTH_BAND_MIN_PX);
  const steps: DepthStep[] = [];

  for (let level = lo + 1; level <= hi; level++) {
    const at = level > 0 ? grab + (level - 0.25) * deeper : grab - (0.75 - level) * shallower;
    const step = level > 0 ? { level, up: at, down: at - band(deeper) } : { level, down: at, up: at + band(shallower) };
    const below = steps.at(-1);

    steps.push(below ? { level, up: Math.max(step.up, below.up), down: Math.max(step.down, below.down) } : step);
  }

  return steps;
};

export const stepLevel = (steps: readonly DepthStep[], lo: number, level: number, x: number) => {
  const up = lo + steps.filter(step => x >= step.up).length;
  const down = lo + steps.filter(step => x > step.down).length;

  return up > level ? up : down < level ? down : level;
};

export type DepthReading = { indent: number; levels: (slot: number) => { lo: number; hi: number }; box: { left: number; right: number } };

export const depthReading = (tree: DropRules & { rows: readonly TreeRow[]; indent: number; bounds?: (() => { left: number; right: number } | undefined) | undefined; accepts?: ((move: { id: string; parent: string | null; index: number }) => boolean) | undefined }, dragged: string, windowWidth: number): DepthReading => ({
  indent: tree.indent,
  levels: (index) => {
    const { rows, remaining, slot, own } = gapAt(tree.rows, dragged, index);
    const legal = legalDepths(remaining, tree, dragged, slot);
    const all = depthsAt(remaining, tree.nests, slot);
    const min = legal[0] ?? all.min;
    const max = legal.at(-1) ?? all.max;

    const takes = (depth: number) => {
      const drop = dropAt(remaining, tree.nests, slot, depth);

      return isInPlace(rows, dragged, drop) || tree.accepts?.({ id: dragged, parent: drop.parent, index: drop.index }) !== false;
    };

    let lo = min, hi = max;

    while (hi >= lo && !takes(hi)) hi--;

    if (hi < lo) return { lo: min - own.depth, hi: max - own.depth };

    while (!takes(lo)) lo++;

    return { lo: lo - own.depth, hi: hi - own.depth };
  },
  box: tree.bounds?.() ?? { left: 0, right: windowWidth },
});

export const legalIndexOf = () => {
  let cached: { rows: readonly TreeRow[]; dragged: string; ok: boolean[] } | null = null;

  return (tree: DropRules & { rows: readonly TreeRow[] }, dragged: string, index: number): boolean => {
    if (!tree.takes) return true;

    if (cached?.rows !== tree.rows || cached.dragged !== dragged) cached = { rows: tree.rows, dragged, ok: legalGaps(tree.rows, tree, dragged) };

    return cached.ok[index] ?? false;
  };
};

export const resolveDrop = (tree: DropRules & { rows: readonly TreeRow[] }, dragged: string, index: number, level: number) => {
  const { rows, remaining, slot, own } = gapAt(tree.rows, dragged, index);
  const gap = legalSlot(remaining, tree, dragged, slot, 0);

  return { rows, gap, drop: dropAt(remaining, tree.nests, gap, nearestDepth(legalDepths(remaining, tree, dragged, gap), own.depth + level)) };
};

export type RowKey = "up" | "down" | "in" | "out";

export const keyMove = (tree: DropRules & { rows: readonly TreeRow[] }, id: string, key: RowKey): { parent: string | null; index: number } | null => {
  const own = tree.rows.find((row) => row.id === id);

  if (!own) return null;
  const siblings = tree.rows.filter((row) => row.parent === own.parent);
  const at = siblings.indexOf(own);
  const takes = (parent: string | null) => tree.takes?.(id, parent) ?? true;

  if (key === "up") return at > 0 && takes(own.parent) ? { parent: own.parent, index: at - 1 } : null;

  if (key === "down") return at < siblings.length - 1 && takes(own.parent) ? { parent: own.parent, index: at + 1 } : null;

  if (key === "in") {
    const above = siblings[at - 1];

    return above && tree.nests(above.id) && takes(above.id) ? { parent: above.id, index: tree.rows.filter((row) => row.parent === above.id).length } : null;
  }

  const parent = tree.rows.find((row) => row.id === own.parent);

  return parent && takes(parent.parent) ? { parent: parent.parent, index: tree.rows.filter((row) => row.parent === parent.parent).indexOf(parent) + 1 } : null;
};
