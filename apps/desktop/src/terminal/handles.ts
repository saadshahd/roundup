export const INDEX_BITS = 24;

const INDEX_MASK = (1 << INDEX_BITS) - 1;

const GENERATION_STEP = 2 ** INDEX_BITS;

export const VIEWED = 1 << INDEX_BITS;

export const EXITED = 1 << (INDEX_BITS + 1);

export const PRESENT = 1 << (INDEX_BITS + 2);

export const createHandles = (seed: (id: string) => void = () => {}) => {
  const ids = new Map<string, number>();
  const names: (string | undefined)[] = [];
  const cells: number[] = [];
  const generations: number[] = [];
  const cell = (at: number): number => cells[at] ?? 0;
  const generation = (at: number): number => generations[at] ?? 0;
  const free: number[] = [];
  const dropped: ((at: number) => void)[] = [];

  const claim = (id: string): number => {
    const known = ids.get(id);

    if (known !== undefined) return known;

    const at = free.pop() ?? names.length;

    ids.set(id, at);
    names[at] = id;
    cells[at] = at;
    generations[at] = generation(at);
    seed(id);

    return at;
  };

  const drop = (id: string): void => {
    const at = ids.get(id);

    if (at === undefined) return;

    ids.delete(id);
    names[at] = undefined;
    cells[at] = at;
    generations[at] = generation(at) + 1;
    free.push(at);

    for (const forget of dropped) forget(at);
  };

  return {
    at: (id: string): number => ids.get(id) ?? -1,
    claim,
    drop,
    name: (at: number): string | undefined => names[at],
    onDrop: (forget: (at: number) => void): void => { dropped.push(forget); },
    flag: (id: string, bit: number): boolean => {
      const at = ids.get(id);

      return at !== undefined && (cell(at) & bit) !== 0;
    },
    set: (id: string, bit: number, on: boolean): boolean => {
      const at = claim(id), before = cell(at);

      cells[at] = on ? before | bit : before & ~bit;

      return cells[at] !== before;
    },
    ids: (): string[] => [...ids.keys()],
    ticket: (id: string): number => {
      const at = claim(id);

      return at + generation(at) * GENERATION_STEP;
    },
    live: (ticket: number): boolean => generation(ticket & INDEX_MASK) === Math.floor(ticket / GENERATION_STEP) && names[ticket & INDEX_MASK] !== undefined,
    flagOf: (ticket: number, bit: number): boolean => (cell(ticket & INDEX_MASK) & bit) !== 0,
  };
};

export type Handles = ReturnType<typeof createHandles>;

export class IndexMap<V> {
  private readonly cells: (V | undefined)[] = [];
  size = 0;

  constructor(private readonly handles: Handles) {
    handles.onDrop(at => { if (this.cells[at] !== undefined) { this.cells[at] = undefined; this.size -= 1; } });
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
