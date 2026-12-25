export type Held<T> = { item: T; gone: boolean };

export const heldRow = <T>(before: readonly Held<T>[], now: readonly T[], key: (item: T) => string, held: boolean): Held<T>[] => {
  const live = new Map(now.map(item => [key(item), item]));

  if (!held) return now.map(item => ({ item, gone: false }));

  const known = new Set(before.map(each => key(each.item)));

  return [
    ...now.filter(item => !known.has(key(item))).map(item => ({ item, gone: false })),
    ...before.map(each => ({ item: live.get(key(each.item)) ?? each.item, gone: !live.has(key(each.item)) })),
  ];
};
