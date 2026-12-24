import type { App as AppCalls } from "../app/seam";
import type { ProjectsState } from "../state/projects";
import type { ProjectAlertLevels } from "../state/projectAlerts";
import { Sortable } from "../ui/sortable";
import { Tabs } from "../ui/Tabs";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import {
  createEffect,
  createMemo,
  createSignal,
  flush,
  For,
  onCleanup,
  Show,
  untrack,
  useContext,
} from "solid-js";
import { applyRef } from "@solidjs/web";
import { CHORDS } from "../keys/chords";
import { provideFocusTarget } from "../keys/focus";
import { registerKeys } from "../keys/registry";
import { strandedTabKeys } from "./strandedTabs";
import { CloseDialog } from "./CloseDialog";
import { ProjectTab, type TabPlaces } from "./ProjectTab";
import { Icon } from "../ink/Icon";
import { ReducedMotionContext } from "../app/reducedMotion";
import { byPointer, createCloseGap, slideFill } from "./barMotion";
import { MARKS, markOf, type Mark, type StripTab } from "./tab";
import "./strip.styles.css";

type Edge = { mark: Mark; count: number; nearest: string };

const sameQuestion = (
  a: StripTab | undefined,
  b: StripTab | undefined,
): boolean =>
  a?.path === b?.path &&
  a?.name === b?.name &&
  a?.running.length === b?.running.length &&
  (a?.running ?? []).every((name, index) => name === b?.running[index]);

const edgeOf = (hidden: StripTab[], nearestFirst: boolean): Edge | null => {
  const marked = hidden.flatMap((tab) => {
    const mark = markOf(tab);

    return mark ? [{ mark, path: tab.path }] : [];
  });

  const nearest = (nearestFirst ? marked[0] : marked.at(-1))?.path;

  if (!nearest) return null;

  return {
    mark: marked.some((entry) => entry.mark === "error")
      ? "error"
      : "needs-you",
    count: marked.length,
    nearest,
  };
};

const createClosing = (props: {
  tabs: StripTab[];
  onClose: (path: string) => void | Promise<void>;
}) => {
  const [asking, setAsking] = createSignal<string | null>(null);
  const [closeOpener, setCloseOpener] = createSignal<HTMLElement>();
  let waiting: string[] = [];

  const question = createMemo(
    () => props.tabs.find((tab) => tab.path === asking()),
    { equals: sameQuestion },
  );

  const requestClose = (tab: StripTab) => {
    if (asking() !== null) return;

    if (tab.exitText !== null || tab.running.length === 0)
      props.onClose(tab.path);
    else {
      const active =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : undefined;

      setCloseOpener(
        active?.classList.contains("tab-close")
          ? (active
              .closest<HTMLElement>(".project-tab")
              ?.querySelector<HTMLElement>(".tab-name-button") ?? active)
          : active,
      );
      setAsking(tab.path);
    }
  };

  const next = () => {
    flush();

    while (asking() === null && waiting.length > 0) {
      const path = waiting.shift();
      const tab = props.tabs.find((each) => each.path === path);

      if (tab) requestClose(tab);
      flush();
    }
  };

  const closeAll = (closing: string[]) => {
    waiting = [];

    for (const path of closing) {
      const tab = props.tabs.find((each) => each.path === path);

      if (tab && tab.exitText === null && tab.running.length > 0)
        waiting.push(path);
      else void props.onClose(path);
    }

    next();
  };

  return {
    asking,
    setAsking,
    closeOpener,
    setCloseOpener,
    question,
    requestClose,
    closeAll,
    next,
  };
};

const sameEdge = (a: Edge | null, b: Edge | null) =>
  a === b ||
  (a !== null &&
    b !== null &&
    a.mark === b.mark &&
    a.count === b.count &&
    a.nearest === b.nearest);

type Span = { from: number; to: number };

const placeOf = (element: HTMLElement, span: Span) => {
  const near = element.offsetLeft;
  const far = near + element.offsetWidth;

  return {
    cut: (near < span.from && far > span.from) || (near < span.to && far > span.to),
    side: far <= span.from ? ("left" as const) : near >= span.to ? ("right" as const) : null,
  };
};

const scanTabs = (
  list: HTMLElement,
  elements: ReadonlyMap<string, HTMLElement>,
  tabs: readonly StripTab[],
  active: string | null,
) => {
  const span: Span = { from: list.scrollLeft, to: list.scrollLeft + list.clientWidth };
  const out: Record<"left" | "right", StripTab[]> = { left: [], right: [] };
  let activeCut = false;

  for (const tab of tabs) {
    const element = elements.get(tab.path);

    if (!element) continue;

    const placed = placeOf(element, span);

    activeCut ||= tab.path === active && placed.cut;

    if (placed.side) out[placed.side].push(tab);
  }

  return { activeCut, hiddenStart: span.from, hiddenEnd: list.scrollWidth - span.to, out };
};

const provideStripTargets = (list: () => HTMLElement | undefined) => {
  provideFocusTarget("strip.selected", () => list()?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]'));
  provideFocusTarget("strip.add", () => list()?.closest(".strip")?.querySelector<HTMLElement>(".strip-add"));
};

const createBarMotion = (props: { tabs: StripTab[]; active: string | null }, list: () => HTMLElement | undefined, elements: ReadonlyMap<string, HTMLElement>) => {
  const reducedMotion = useContext(ReducedMotionContext);
  const reduced = () => reducedMotion?.() ?? false;
  const closeGap = createCloseGap(() => untrack(reduced));

  createEffect(() => props.tabs.map(tab => tab.path).join("\n"), () => {
    const inner = list();
    const add = inner?.closest<HTMLElement>(".strip")?.querySelector<HTMLElement>(".strip-add");

    if (inner) closeGap(inner, new Map([...elements, ...(add ? [["+", add] as const] : [])]));
  });

  const fillOf = (path: string | null) => path === null ? null : elements.get(path)?.querySelector(".tab-fill") ?? null;

  createEffect(() => props.active, (path, before) => {
    const from = fillOf(before ?? null);
    const to = fillOf(path);

    if (from && to && from !== to && byPointer() && !untrack(reduced)) slideFill(from, to);
  });
};

const createOverflow = (props: { tabs: StripTab[]; active: string | null }) => {
  const [left, setLeft] = createSignal<Edge | null>(null, { equals: sameEdge });

  const [right, setRight] = createSignal<Edge | null>(null, {
    equals: sameEdge,
  });

  const [cutStart, setCutStart] = createSignal(0);
  const [cutEnd, setCutEnd] = createSignal(0);
  const elements = new Map<string, HTMLElement>();
  let list: HTMLDivElement | undefined;

  provideStripTargets(() => list);

  const [listElement, setListElement] = createSignal<HTMLDivElement | undefined>(undefined, { ownedWrite: true });
  let observer: ResizeObserver | undefined;

  const listRef = () => {
    onCleanup(() => setListElement(undefined));

    return (element: HTMLDivElement) => {
      list = element;
      setListElement(element);
    };
  };

  let settling = 0;
  let flips = 0;

  const measure = () => {
    if (!list || list.clientWidth === 0) {
      setLeft(null);
      setRight(null);
      setCutStart(0);
      setCutEnd(0);

      return;
    }

    const { activeCut, hiddenStart, hiddenEnd, out } = scanTabs(list, elements, props.tabs, props.active);
    const nextLeft = edgeOf(out.left, false);
    const nextRight = edgeOf(out.right, true);

    const slotsChanged =
      (left() === null) !== (nextLeft === null) ||
      (right() === null) !== (nextRight === null);

    if (settling > 0) {
      settling -= 1;

      if (activeCut && props.active) unrevealed = props.active;
    }

    if (slotsChanged && flips < 4) {
      flips += 1;
      settling = 2;
    }

    setCutStart(Math.max(0, hiddenStart));
    setCutEnd(Math.max(0, hiddenEnd));
    setLeft(nextLeft);
    setRight(nextRight);
    revealOpen();
  };

  const tabRef = (path: string) => {
    let shown: HTMLElement | undefined;

    onCleanup(() => {
      if (shown) observer?.unobserve(shown);
      elements.delete(path);
    });

    return (element: HTMLElement) => {
      shown = element;
      elements.set(path, element);
      observer?.observe(element);
    };
  };

  const reveal = (path: string) => {
    const element = elements.get(path);

    if (!list || !element || list.scrollWidth <= list.clientWidth) return;

    element.scrollIntoView({ inline: "nearest", block: "nearest" });

    const frame = list.getBoundingClientRect();
    const box = element.getBoundingClientRect();

    if (box.left < frame.left)
      list.scrollLeft -= Math.ceil(frame.left - box.left);
    else if (box.right > frame.right && box.width <= frame.width)
      list.scrollLeft += Math.ceil(box.right - frame.right);
  };

  let unrevealed: string | null = null;

  const revealOpen = () => {
    if (
      !unrevealed ||
      !list ||
      list.clientWidth === 0 ||
      !elements.has(unrevealed)
    )
      return;

    reveal(unrevealed);
    unrevealed = null;
  };

  const layoutKey = createMemo(() =>
    props.tabs.map((tab) => `${tab.path}:${markOf(tab)}`).join(),
  );

  createEffect(layoutKey, () => untrack(measure));

  createBarMotion(props, () => list, elements);

  createEffect(
    () => props.active,
    (path) => {
      flips = 0;
      unrevealed = path;
      queueMicrotask(revealOpen);
    },
  );

  createEffect(
    () => ({ mounted: listElement(), open: props.active }),
    ({ mounted, open }) => {
      if (typeof ResizeObserver === "undefined" || !mounted) return;
      unrevealed = open;

      observer = new ResizeObserver((entries) => {
        const active = props.active;

        if (
          active &&
          entries.some((entry) => entry.target === elements.get(active))
        )
          unrevealed = active;
        measure();
      });

      observer.observe(mounted);

      for (const element of elements.values()) observer.observe(element);

      return () => observer?.disconnect();
    },
  );

  return { left, right, cutStart, cutEnd, listRef, tabRef, reveal, measure, elementOf: (path: string) => elements.get(path) };
};

const EdgeSlot = (props: {
  side: "left" | "right";
  shown: Edge | null;
  onReveal: (path: string) => void;
}) => (
  <Show when={props.shown}>
    {(hidden) => (
      <div class="strip-slot" data-side={props.side}>
        <IconButton
          class={`strip-edge strip-edge-${props.side} ink`}
          data-tone={MARKS[hidden().mark].tone}
          data-kind={hidden().mark}
          aria-label={copy.hiddenAttention(
            hidden().count,
            MARKS[hidden().mark].label.toLowerCase(),
            props.side,
          )}
          onClick={() => props.onReveal(hidden().nearest)}
        >
          <Show when={props.side === "left"}><Icon name="left" /></Show>
          <span
            class="tab-mark ink"
            data-tone={MARKS[hidden().mark].tone}
            aria-hidden="true"
          />
          <Show when={hidden().count > 1}><span class="strip-edge-count">{hidden().count}</span></Show>
          <Show when={props.side === "right"}><Icon name="right" /></Show>
        </IconButton>
      </div>
    )}
  </Show>
);

export const Strip = (props: {
  tabs: StripTab[];
  active: string | null;
  onSelect: (path: string) => void;
  onMark: (path: string) => void;
  onRename: (path: string, name: string, base?: string) => ReturnType<ProjectsState["rename"]>;
  onClose: (path: string) => void | Promise<void>;
  onReorder: (paths: string[]) => void;
  alerts: ProjectAlertLevels;
  onChoose: () => void;
  onDay: (path: string, call: "callItADay" | "pickUp") => void;
  places?: (path: string) => TabPlaces;
  app: Pick<AppCalls, "showContextMenu" | "ask" | "writeClipboardText">;
}) => {
  const { left, right, cutStart, cutEnd, listRef, tabRef, reveal, measure, elementOf } = createOverflow(props);

  const {
    asking,
    setAsking,
    closeOpener,
    setCloseOpener,
    question,
    requestClose,
    closeAll,
    next,
  } = createClosing(props);

  const paths = createMemo(() => props.tabs.map((tab) => tab.path), { equals: (a, b) => a.length === b.length && a.every((path, at) => path === b[at]) });

  const otherProject = () => ({
    available: () =>
      !asking() &&
      props.tabs.length >= 2 &&
      props.tabs.some((tab) => markOf(tab) !== null),
    invoke: () => {
      if (props.tabs.length < 2) return;

      const at = props.tabs.findIndex((tab) => tab.path === props.active);

      const marked = [
        ...props.tabs.slice(at + 1),
        ...props.tabs.slice(0, at),
      ].find((tab) => markOf(tab) !== null);

      if (marked) props.onMark(marked.path);
      else if (props.active) props.onMark(props.active);
    },
  });

  registerKeys({ kind: "app" }, [{ action: CHORDS["attention.other-project"], capture: otherProject }]);

  registerKeys(
    { kind: "app" },
    strandedTabKeys({
      paths: () => paths(),
      active: () => props.active,
      focusTab: (path) =>
        elementOf(path)?.querySelector<HTMLElement>("[role=tab]")?.focus(),
    }),
  );

  return (
    <div
      class="strip"
      onFocusIn={(press) => {
        if (!asking() && press.target === closeOpener())
          setCloseOpener(undefined);
      }}
    >
      <div class="strip-scroll">
        <EdgeSlot side={copy.left} shown={left()} onReveal={reveal} />
        <Tabs.List
          class="tablist"
          aria-label={copy.projects}
          ref={listRef()}
          onScroll={measure}
          style={{
            "--cut-start": `${cutStart()}px`,
            "--cut-end": `${cutEnd()}px`,
          }}
          render={(list) => (
            <Sortable.Root
              {...list}
              ref={(element) => applyRef(list.ref, element)}
              plain horizontal
              ids={paths()}
              onOrderChange={(ids) => props.onReorder(ids)}
            >
              <For each={paths()}>
                {(path, at) => {
                  const tab = createMemo<StripTab>(
                    (last) =>
                      props.tabs.find((each) => each.path === path) ?? last!,
                  );

                  return (
                    <Sortable.Item id={path} index={at()}>
                      {(sort) => (
                        <ProjectTab
                          sort={sort}
                          tab={tab()}
                          selected={path === props.active}
                          closeFocus={
                            !asking() &&
                            closeOpener()
                              ?.closest(".project-tab")
                              ?.getAttribute("data-path") === path
                          }
                          ref={tabRef(path)}
                          onMark={() => props.onMark(path)}
                          onRename={(name, base) =>
                            props.onRename(path, name, base)
                          }
                          onClose={() => requestClose(tab())}
                          closing={{
                            others:
                              paths().length > 1
                                ? () =>
                                    closeAll(
                                      paths().filter((each) => each !== path),
                                    )
                                : undefined,
                            left:
                              at() > 0
                                ? () => closeAll(paths().slice(0, at()))
                                : undefined,
                            right:
                              at() < paths().length - 1
                                ? () => closeAll(paths().slice(at() + 1))
                                : undefined,
                          }}
                          app={props.app}
                          places={props.places?.(path)}
                          onDay={(call) => props.onDay(path, call)}
                          alerts={props.alerts.level(path)}
                          onAlerts={(level) => props.alerts.set(path, level)}
                        />
                      )}
                    </Sortable.Item>
                  );
                }}
              </For>
            </Sortable.Root>
          )}
        />
        <EdgeSlot side={copy.right} shown={right()} onReveal={reveal} />
      </div>
      <IconButton
        data-flat-add=""
        class="strip-add"
        aria-label={copy.openAFolder}
        onClick={() => props.onChoose()}
      >
        <Icon name="plus" />
      </IconButton>
      <CloseDialog
        app={props.app}
        opener={closeOpener()}
        tab={question()}
        onCancel={() => {
          setAsking(null);
          next();
        }}
        onStop={() => {
          const path = asking();

          if (!path) return;
          setAsking(null);

          const closed = props.onClose(path);

          next();

          return closed;
        }}
      />
    </div>
  );
};
