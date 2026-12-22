export type ClosedTab = { path: string; index: number };

export const createClosedTabs = () => {
  let closed: ClosedTab[] = [];

  return {
    record: (path: string, index: number) => { closed = [...closed.filter(entry => entry.path !== path), { path, index }]; },
    take: (open: readonly string[]): ClosedTab | undefined => {
      for (let entry = closed.pop(); entry; entry = closed.pop()) if (!open.includes(entry.path)) return entry;
    },
  };
};
