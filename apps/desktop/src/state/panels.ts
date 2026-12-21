import { createSignal, onCleanup, untrack } from "solid-js";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Panel } from "@contracts/extension/Panel";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";

const NODE_PREFIX = "ext:";

/** EP12: the folder an Extension's node is keyed by. */
export const dirOf = (nodeId: string): string => nodeId.startsWith(NODE_PREFIX) ? nodeId.slice(NODE_PREFIX.length) : nodeId;

/** The ids of a panel's waits, in the order the panel lists them. */
export const waitsOf = (panel: Panel): string[] => {
  const walk = (id: string, seen: Set<string>): string[] => {
    const element = panel.elements[id];

    if (!element || seen.has(id)) return [];
    seen.add(id);

    if (element.kind === "wait-row") return [id];

    return "children" in element ? element.children.flatMap(child => walk(child, seen)) : [];
  };

  return walk(panel.root, new Set());
};

/** EP8: each Extension's current panel as the App last read it, and which of its waits the owner chose. A panel that goes away stays: the last one is drawn while its node is down. */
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
      // The panel already drawn stays; the next `panel.changed` reads again.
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

    if (own !== undefined && (waits.includes(own) || panel.elements[own]?.kind === "card")) return own;

    const named = waits.find(id => {
      const element = panel.elements[id];

      return element?.kind === "wait-row" && element.selected === true;
    });

    return named ?? waits[0];
  };

  return {
    current: (dir: string): CurrentPanel | undefined => panels()[dir],
    read,
    chosen,
    /** EP20: the newest press of an ask button; the Ask bar opens on it. Each press is a new value, and it applies once: `spendAsk` clears it. */
    asking,
    askOn: (mode: string, item: string) => { setAsking({ mode, item }); },
    spendAsk: () => { setAsking(null); },
    choose: (dir: string, id: string) => { setPicked(all => ({ ...all, [dir]: id })); },
    /** ↑ and ↓: App state only; nothing is sent to the Extension. */
    move: (dir: string, step: 1 | -1) => {
      const panel = panels()[dir]?.panel;
      const at = chosen(dir);

      if (!panel || at === undefined) return;

      const waits = waitsOf(panel);
      const next = waits[Math.min(waits.length - 1, Math.max(0, waits.indexOf(at) + step))];

      if (next !== undefined) setPicked(all => ({ ...all, [dir]: next }));
    },
  };
};

export type Panels = ReturnType<typeof createPanels>;
