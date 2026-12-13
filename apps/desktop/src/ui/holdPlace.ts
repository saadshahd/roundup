import { onSettled } from "solid-js";

/** The nearest ancestor whose overflow-y scrolls, whether or not it overflows yet. */
export const scrollingParent = (element: Element): HTMLElement | null => {
  for (let node = element.parentElement; node; node = node.parentElement) if (/auto|scroll/.test(getComputedStyle(node).overflowY)) return node;

  return null;
};

const firstVisible = (scroller: Element): { row: Element; offset: number } | null => {
  const top = scroller.getBoundingClientRect().top;
  let row: Element = scroller;

  for (;;) {
    const next = [...row.children].find(child => child.getBoundingClientRect().height > 0 && child.getBoundingClientRect().bottom > top);

    if (!next) break;
    row = next;
  }

  return row === scroller ? null : { row, offset: row.getBoundingClientRect().top - top };
};

/** U8890a: after rows change above the first visible row, `scrollTop` takes the drift, so that row keeps its offset. WebKit does not anchor natively. At `scrollTop` 0 nothing moves, so a new first row shows. `host` is watched; `scroller` names the element that scrolls it, `host` itself unless it is resolved later. Returns the stop function. */
export const holdPlace = (host: Element, scroller: () => Element | null = () => host): (() => void) => {
  let anchor: ReturnType<typeof firstVisible> = null;
  // Reading `scrollTop` forces layout, and a change at the top moves nothing, so a settle reads it only once the scroller sat below its top at the last record; a scroll records again.
  let scrolled = false;
  let recorded: Element | null = null;

  const record = () => {
    const element = scroller();

    // A scroller outside the host sends no scroll event through the host's capture listener.
    if (element !== recorded) {
      if (recorded && !host.contains(recorded)) recorded.removeEventListener("scroll", record);

      // listener-owner: the returned stop function removes it.
      if (element && !host.contains(element)) element.addEventListener("scroll", record, { passive: true });

      recorded = element;
    }

    scrolled = element !== null && element.scrollTop > 0;
    anchor = scrolled && element ? firstVisible(element) : null;
  };

  const settle = () => {
    const element = scroller();

    if (element && scrolled && anchor?.row.isConnected && element.scrollTop > 0) {
      const drift = anchor.row.getBoundingClientRect().top - element.getBoundingClientRect().top - anchor.offset;

      if (drift) element.scrollTop += drift;
    }

    if (scrolled || element !== recorded) record();
  };

  record();
  const watch = new MutationObserver(settle);
  watch.observe(host, { childList: true, subtree: true, characterData: true });
  // listener-owner: the returned stop function removes it.
  host.addEventListener("scroll", record, { capture: true, passive: true });

  return () => { watch.disconnect(); host.removeEventListener("scroll", record, { capture: true }); recorded?.removeEventListener("scroll", record); };
};

/** `holdPlace` for an element a component draws: call it in the component body and pass the result as the element's `ref`; it stops with the component. `scroller` names the scrolling element from the host, resolved at each change. */
export const holdingPlace = (scroller?: (host: HTMLElement) => Element | null) => {
  let host: HTMLElement | undefined;

  onSettled(() => {
    const element = host;

    return element ? holdPlace(element, scroller && (() => scroller(element))) : undefined;
  });

  return (element: HTMLElement): void => { host = element; };
};
