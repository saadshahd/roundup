export const INDEX_BITS = 24;

const INDEX_MASK = (1 << INDEX_BITS) - 1;

export const VIEWED = 1 << INDEX_BITS;

export const EXITED = 1 << (INDEX_BITS + 1);

export const PRESENT = 1 << (INDEX_BITS + 2);

export type Layout = { anchors: ReadonlyMap<string, number>; base: number };

export const createHandles = (layout: () => Layout, seed: (id: string) => void = () => {}) => {
  let ids = new Map<string, number>();
  let names: (string | undefined)[] = [];
  let cells: number[] = [];
  let free: number[] = [];
  let top = 0;
  const moved: ((to: (at: number) => number | undefined) => void)[] = [];
  const dropped: ((at: number) => void)[] = [];

  const claim = (id: string): number => {
    const known = ids.get(id);

    if (known !== undefined) return known;

    const { anchors, base } = layout();
    const at = anchors.get(id) ?? free.pop() ?? Math.max(top, base);

    top = Math.max(top, at + 1);
    ids.set(id, at);
    names[at] = id;
    cells[at] = at;
    seed(id);

    return at;
  };

  const drop = (id: string): void => {
    const at = ids.get(id);

    if (at === undefined) return;

    ids.delete(id);
    names[at] = undefined;
    cells[at] = at;

    if (at >= layout().base) free.push(at);

    for (const forget of dropped) forget(at);
  };

  const rebase = (): void => {
    const { anchors, base } = layout();
    const next = new Map<string, number>();
    let spill = base;

    for (const id of ids.keys()) next.set(id, anchors.get(id) ?? spill++);

    const was = names, flags = cells;

    names = [];
    cells = [];
    free = [];
    top = spill;

    for (const [id, at] of next) {
      names[at] = id;
      cells[at] = at | ((flags[ids.get(id) ?? -1] ?? 0) & ~INDEX_MASK);
    }

    ids = next;

    for (const remap of moved) remap(old => {
      const id = was[old];

      return id === undefined ? undefined : next.get(id);
    });
  };

  return {
    at: (id: string): number => ids.get(id) ?? -1,
    claim,
    drop,
    rebase,
    name: (at: number): string | undefined => names[at],
    onDrop: (forget: (at: number) => void): void => { dropped.push(forget); },
    onMove: (remap: (to: (at: number) => number | undefined) => void): void => { moved.push(remap); },
    flag: (id: string, bit: number): boolean => {
      const at = ids.get(id);

      return at !== undefined && ((cells[at] ?? 0) & bit) !== 0;
    },
    set: (id: string, bit: number, on: boolean): boolean => {
      const at = claim(id), before = cells[at] ?? at;

      cells[at] = on ? before | bit : before & ~bit;

      return cells[at] !== before;
    },
    ids: (): string[] => [...ids.keys()],
  };
};

export type Handles = ReturnType<typeof createHandles>;

export class IndexMap<V> {
  private cells: (V | undefined)[] = [];
  size = 0;

  constructor(private readonly handles: Handles) {
    handles.onDrop(at => { if (this.cells[at] !== undefined) { this.cells[at] = undefined; this.size -= 1; } });
    handles.onMove(to => {
      const next: (V | undefined)[] = [];

      this.cells.forEach((value, at) => {
        const target = to(at);

        if (value !== undefined && target !== undefined) next[target] = value;
      });
      this.cells = next;
      this.size = next.filter(value => value !== undefined).length;
    });
  }

  get(id: string): V | undefined { return this.cells[this.handles.at(id)]; }

  has(id: string): boolean { return this.get(id) !== undefined; }

  set(id: string, value: V): this {
    const at = this.handles.claim(id);

    if (this.cells[at] === undefined) this.size += 1;

    this.cells[at] = value;

    return this;
  }

  delete(id: string): boolean {
    const at = this.handles.at(id);

    if (at < 0 || this.cells[at] === undefined) return false;

    this.cells[at] = undefined;
    this.size -= 1;

    return true;
  }

  clear(): void { this.cells.length = 0; this.size = 0; }

  *entries(): IterableIterator<[string, V]> {
    for (let at = 0; at < this.cells.length; at += 1) {
      const value = this.cells[at], id = this.handles.name(at);

      if (value !== undefined && id !== undefined) yield [id, value];
    }
  }

  [Symbol.iterator](): IterableIterator<[string, V]> { return this.entries(); }

  *values(): IterableIterator<V> { for (const [, value] of this.entries()) yield value; }
}
