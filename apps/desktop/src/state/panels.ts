import { createSignal, onCleanup, untrack } from "solid-js";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import type { Panel } from "@contracts/extension/Panel";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";

const NODE_PREFIX = "ext:";

export const dirOf = (nodeId: string): string => nodeId.startsWith(NODE_PREFIX) ? nodeId.slice(NODE_PREFIX.length) : nodeId;

const gather = (panel: Panel, own: (id: string, element: Element) => string[] | undefined): string[] => {
  const walk = (id: string, seen: Set<string>): string[] => {
    const element = panel.elements[id];

    if (!element || seen.has(id)) return [];
    seen.add(id);

    return own(id, element) ?? ("children" in element ? element.children.flatMap(child => walk(child, seen)) : []);
  };

  return walk(panel.root, new Set());
};

export const waitsOf = (panel: Panel): string[] => gather(panel, (id, element) => element.kind === "wait-row" ? [id] : undefined);

export const itemsOf = (panel: Panel): string[] => gather(panel, (id, element) => element.kind === "columns" ? element.columns.flatMap(column => column.cards) : element.kind === "list-row" ? [id] : undefined);

export const createPanels = (app: Pick<AppSeam, "rpc">, events: Pick<Events, "subscribe">) => {
  const [panels, setPanels] = createSignal<Readonly<Record<string, CurrentPanel>>>({});
  const [picked, setPicked] = createSignal<Readonly<Record<string, string>>>({});
  const [asking, setAsking] = createSignal<{ mode: string; item: string } | null>(null);
  const asked = new Set<string>();

  const read = async (dir: string): Promise<void> => {
    asked.add(dir);

    try {
      const current = await app.rpc("panel.read", { dir });

      setPanels(all => ({ ...all, [dir]: current.panel || !all[dir] ? current : { ...current, panel: all[dir].panel ?? null, render: all[dir].render ?? null } }));

      const fallback = chosen(dir);

      if (fallback !== undefined && picked()[dir] !== fallback) setPicked(all => ({ ...all, [dir]: fallback }));
    } catch {
    }
  };

  const stop = events.subscribe(event => {
    if (event.name === "panel.changed" && asked.has(event.data.dir)) untrack(() => void read(event.data.dir));
  });

  onCleanup(stop);

  const chosen = (dir: string): string | undefined => {
    const panel = panels()[dir]?.panel;

    if (!panel) return undefined;

    const waits = waitsOf(panel);
    const own = picked()[dir];

    if (own !== undefined && (waits.includes(own) || itemsOf(panel).includes(own))) return own;

    const named = waits.find(id => {
      const element = panel.elements[id];

      return element?.kind === "wait-row" && element.selected === true;
    });

    return named ?? waits[0] ?? itemsOf(panel)[0];
  };

  return {
    current: (dir: string): CurrentPanel | undefined => panels()[dir],
    read,
    chosen,
    asking,
    askOn: (mode: string, item: string) => { setAsking({ mode, item }); },
    spendAsk: () => { setAsking(null); },
    forget: (dir: string) => { setPicked(({ [dir]: _gone, ...rest }) => rest); },
    choose: (dir: string, id: string) => { setPicked(all => ({ ...all, [dir]: id })); },
    move: (dir: string, step: 1 | -1) => {
      const panel = panels()[dir]?.panel;
      const at = chosen(dir);

      if (!panel || at === undefined) return;

      const waits = waitsOf(panel);
      const rows = waits.includes(at) ? waits : itemsOf(panel);
      const next = rows[Math.min(rows.length - 1, Math.max(0, rows.indexOf(at) + step))];

      if (next !== undefined) setPicked(all => ({ ...all, [dir]: next }));
    },
  };
};

export type Panels = ReturnType<typeof createPanels>;
