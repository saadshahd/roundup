import { captureFocus, focusTarget } from "../keys/focus";
import type { RailState } from "../state/rail";
import type { App, AppSeam, FileDrop, Unsubscribe } from "../app/seam";

export const HOLD_MS = 600;

type Listener = (drop: FileDrop) => void;

const SELECTOR = { row: ".rail-row[data-id]", tab: ".project-tab[data-path]" } as const;

const centre = (box: DOMRect) => ({ x: box.left + box.width / 2, y: box.top + box.height / 2 });

export const createDropTargets = (
  app: App,
  host: { rail: () => RailState | undefined; select: (path: string) => void },
) => {
  const feed = new Set<Listener>();
  let marked = new Map<Element, string>();
  let kept: { element: HTMLElement; timer: ReturnType<typeof setTimeout> } | null = null;

  const emit = (drop: FileDrop) => feed.forEach((listener) => listener(drop));

  const cancelHold = () => {
    if (kept) clearTimeout(kept.timer);

    kept = null;
  };

  const mark = (next: Map<Element, string>) => {
    marked.forEach((_, element) => {
      if (!next.has(element)) element.removeAttribute("data-drop");
    });
    next.forEach((value, element) => {
      if (marked.get(element) !== value) element.setAttribute("data-drop", value);
    });
    marked = next;
  };

  const clear = () => {
    cancelHold();
    mark(new Map());
  };

  const selectedNode = () => {
    const rail = host.rail();

    return rail?.nodes.find((node) => node.id === rail.selected());
  };

  const receiver = (): Element | null => {
    const node = selectedNode();
    const rail = host.rail();

    if (node === undefined || rail === undefined) return null;

    return rail.exitOf(node) === null ? focusTarget("pane.terminal")?.closest(".pane-body") ?? null : null;
  };

  const open = (element: HTMLElement) => {
    if (element.matches(SELECTOR.tab)) host.select(element.dataset.path ?? "");
    else host.rail()?.select(element.dataset.id ?? null);
  };

  const hit = (x: number, y: number) => document.elementsFromPoint(x, y)[0]?.closest<HTMLElement>(`${SELECTOR.row}, ${SELECTOR.tab}`) ?? null;

  const over = (drop: FileDrop) => {
    if (drop.x < 0 || drop.y < 0 || drop.x >= window.innerWidth || drop.y >= window.innerHeight) return clear();

    const target = hit(drop.x, drop.y);
    const next = new Map<Element, string>();

    document.querySelectorAll(`${SELECTOR.row}, ${SELECTOR.tab}`).forEach((element) => next.set(element, "target"));

    const pane = receiver();

    if (pane) next.set(pane, "target");

    if (target) next.set(target, "hover");

    mark(next);

    if (kept?.element === target) return;

    cancelHold();

    if (target) {
      const focus = captureFocus();
      kept = { element: target, timer: setTimeout(() => focus(() => open(target)), HOLD_MS) };
    }
  };

  const land = async (drop: FileDrop) => {
    const target = hit(drop.x, drop.y);

    clear();

    if (drop.paths.length === 0) return;

    if (target === null) return emit(drop);

    open(target);

    await Promise.resolve();

    const box = receiver()?.getBoundingClientRect();

    emit(box ? { ...drop, ...centre(box) } : drop);
  };

  const handle: Listener = (drop) => {
    if (drop.phase === "over") {
      over(drop);
      emit(drop);
    } else if (drop.phase === "leave") {
      clear();
      emit(drop);
    } else {
      void land(drop);
    }
  };

  const routed: App = {
    ...app,
    forProject: (path) => {
      const calls: AppSeam = app.forProject(path);

      return {
        ...calls,
        onFileDrop: (listener) => {
          feed.add(listener);

          return () => feed.delete(listener);
        },
      };
    },
  };

  return { app: routed, start: (): Unsubscribe => app.onFileDrop(handle) };
};
