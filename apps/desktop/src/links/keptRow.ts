export type Kept<T> = { item: T; gone: boolean };

export const keptRow = <T>(before: readonly Kept<T>[], now: readonly T[], key: (item: T) => string, kept: boolean): Kept<T>[] => {
  const live = new Map(now.map(item => [key(item), item]));

  if (!kept) return now.map(item => ({ item, gone: false }));

  const known = new Set(before.map(each => key(each.item)));

  return [
    ...now.flatMap(item => (known.has(key(item)) ? [] : [{ item, gone: false }])),
    ...before.map(each => ({ item: live.get(key(each.item)) ?? each.item, gone: !live.has(key(each.item)) })),
  ];
};
