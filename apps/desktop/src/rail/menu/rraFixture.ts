import type { createFakeApp } from "../../testing/fakeApp";

type Shown = ReturnType<typeof createFakeApp>["shownMenus"][number]["items"][number];

const mark = (item: Shown) => `${item.label}${item.children ? " ›" : ""}${item.checked ? " ✓" : ""}`;

export const bandsOf = (items: readonly Shown[]): { group: string; labels: string[] }[] =>
  items.reduce<{ group: string; labels: string[] }[]>((bands, item) => {
    const group = item.group ?? "";
    const last = bands.at(-1);

    if (last?.group === group) last.labels.push(mark(item));
    else bands.push({ group, labels: [mark(item)] });

    return bands;
  }, []);

export const menuBands = (app: Pick<ReturnType<typeof createFakeApp>, "shownMenus">) => bandsOf(app.shownMenus.at(-1)?.items ?? []).map(band => band.labels);

export const childBands = (app: Pick<ReturnType<typeof createFakeApp>, "shownMenus">, label: string) =>
  bandsOf(app.shownMenus.at(-1)?.items.find(item => item.label === label)?.children ?? []).map(band => band.labels);
