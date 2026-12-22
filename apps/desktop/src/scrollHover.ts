import { OverlayScrollbars } from "overlayscrollbars";
import type { OverlayScrollbars as Scrollbars } from "overlayscrollbars";
import scrollbarStyles from "./scrollbar.css?inline";
import overlayStyles from "overlayscrollbars/styles/overlayscrollbars.css?inline";
import "overlayscrollbars/styles/overlayscrollbars.css";

const IDLE_MS = 500;

/** The pending hide timer and the time before which the bar must stay shown. */
const idle = new WeakMap<Element, { timer: ReturnType<typeof setTimeout>; until: number }>();

/** Z3742a: xterm 6 owns a virtual scrollbar, not a native overflow viewport.
 * Its public API has no scroll-only auto-hide delay; keep this timer only there.
 * Capability probes and CSS fallback failure: Issues #3742 and #4094. */
export const showScrollbars = (element: HTMLElement): void => {
  const until = performance.now() + IDLE_MS;
  const pending = idle.get(element);

  // U6283a: a bar already shown extends its deadline; it gets no attribute write and no new timer.
  if (pending) {
    pending.until = until;

    return;
  }

  const hide = () => {
    const entry = idle.get(element);

    if (entry && entry.until > performance.now()) {
      entry.timer = setTimeout(hide, entry.until - performance.now());

      return;
    }

    element.removeAttribute("data-scroll-active");
    idle.delete(element);
  };

  element.setAttribute("data-scroll-active", "");
  idle.set(element, { timer: setTimeout(hide, IDLE_MS), until });
};

/** Z3742a/U7543b: the library's own in-host mode wraps a host's children in a viewport element. Solid
 * inserts later children straight into the host, outside that wrapper (probed: after wrapping, a
 * second render put its nodes beside the viewport, so they never scrolled), so every Solid-owned
 * host keeps the host itself as the viewport and its bars in an external slot. The slot joins the
 * host's parent, absolutely placed from the host's rect measured against the slot's own containing block (a
 * fixed dialog host has no offsetParent), which scrolls with every ancestor, so the bar never
 * leaves its edge and nothing re-places it on scroll. The library owns visibility, drag, geometry
 * and its idle delay. See #3742/#4094. */
export const trackScrollbars = (doc: Document): void => {
  const entries = new Map<HTMLElement, { bars: Scrollbars; slot: HTMLElement; width: number; height: number }>();
  const roots = new Map<Document | ShadowRoot, MutationObserver>();

  const place = (element: HTMLElement, slot: HTMLElement) => {
    const hidden = !element.checkVisibility() || !element.clientWidth || !element.clientHeight;

    if (slot.hidden !== hidden) slot.hidden = hidden;

    if (hidden) return;

    // Placed from the slot's own containing block, so a fixed host (a dialog, whose offsetParent is null) still gets its bar on its edge.
    const rect = element.getBoundingClientRect();
    const parent = slot.offsetParent;
    const view = element.ownerDocument.defaultView;

    const origin =
      parent instanceof HTMLElement && !(parent === element.ownerDocument.body && getComputedStyle(parent).position === "static")
        ? (() => {
            const box = parent.getBoundingClientRect();

            return { x: box.left + parent.clientLeft - parent.scrollLeft, y: box.top + parent.clientTop - parent.scrollTop };
          })()
        : { x: -(view?.scrollX ?? 0), y: -(view?.scrollY ?? 0) };

    const styles = {
      left: `${rect.left + element.clientLeft - origin.x}px`,
      top: `${rect.top + element.clientTop - origin.y}px`,
      width: `${element.clientWidth}px`,
      height: `${element.clientHeight}px`,
    };

    for (const [name, value] of Object.entries(styles)) {
      if (slot.style.getPropertyValue(name) !== value) slot.style.setProperty(name, value);
    }
  };

  const resize = new ResizeObserver((records) => {
    for (const { target } of records) {
      if (!(target instanceof HTMLElement)) continue;
      const entry = entries.get(target);

      if (entry) {
        entry.width = target.scrollWidth;
        entry.height = target.scrollHeight;
        place(target, entry.slot);
      }
    }
  });

  const discover = (root: ParentNode) => {
    const candidates = root instanceof HTMLElement ? [root, ...root.querySelectorAll<HTMLElement>("*")] : root.querySelectorAll<HTMLElement>("*");

    for (const element of candidates) {
      if (element.closest(".scrollbar-slot, .os-size-observer, .os-trinsic-observer, .xterm")) continue;

      if (element.shadowRoot) observe(element.shadowRoot);

      if (entries.has(element) || element === doc.body || element === doc.documentElement) continue;

      const style = getComputedStyle(element);
      const x = /auto|scroll/.test(style.overflowX);
      const y = /auto|scroll/.test(style.overflowY);

      // Explicitly hidden bars (Rail and tab strips) retain their existing policy.
      if ((!x && !y) || style.scrollbarWidth === "none") continue;

      const slot = doc.createElement("div");

      slot.className = "scrollbar-slot";
      slot.setAttribute("aria-hidden", "true");
      element.parentNode?.appendChild(slot);

      const bars = OverlayScrollbars({ target: element, elements: { viewport: element }, scrollbars: { slot } }, {
        overflow: { x: x ? "scroll" : "hidden", y: y ? "scroll" : "hidden" },
        scrollbars: { theme: "app-scrollbar", autoHide: "scroll", autoHideDelay: IDLE_MS, autoHideSuspend: false, dragScroll: true, clickScroll: false },
      });

      entries.set(element, { bars, slot, width: element.scrollWidth, height: element.scrollHeight });
      resize.observe(element);
      place(element, slot);
    }
  };

  /** Drops the bars and slot of every scroll area that left the document. */
  const prune = () => {
    for (const [element, { bars, slot }] of entries) {
      if (element.isConnected) continue;

      resize.unobserve(element);
      bars.destroy();
      slot.remove();
      entries.delete(element);
    }

    for (const [root, observer] of roots) {
      if (root instanceof ShadowRoot && !root.host.isConnected) {
        observer.disconnect();
        roots.delete(root);
      }
    }
  };

  /** Places the bars a change at `changed` can move: a host whose parent holds the change, or sits inside it. Every bar when `changed` is empty. */
  const flush = (changed: readonly Node[] = []) => {
    prune();

    for (const [element, { slot }] of entries) {
      const parent = element.parentNode;

      if (!changed.length || (parent && changed.some((node) => parent.contains(node) || node.contains(parent)))) place(element, slot);
    }
  };

  const observe = (root: Document | ShadowRoot) => {
    if (roots.has(root)) return;

    if (root instanceof ShadowRoot) {
      const sheet = new CSSStyleSheet();

      sheet.replaceSync(`${overlayStyles}\n${scrollbarStyles}`);
      root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
    }

    // U3800g: a drop's task only records what changed; the rescan runs at the next frame, once for every record that landed before it.
    const added = new Set<Element>();
    const changed = new Set<Node>();
    let scanning = 0;

    const scan = () => {
      scanning = 0;
      const mounted = [...added];
      const moved = [...changed];

      added.clear();
      changed.clear();

      for (const node of mounted) if (node.isConnected) discover(node);

      // U6283a: records from inside a Terminal move no tracked bar, so they place nothing. U8893a: a bar re-places only when the change is in or around its host's parent.
      if (moved.length) flush(moved);
    };

    const observer = new MutationObserver((records) => {
      for (const record of records) {
        if (record.target instanceof Element && record.target.closest(".scrollbar-slot, .os-size-observer, .os-trinsic-observer, .xterm")) continue;

        changed.add(record.target);

        // A newly mounted node can itself be the viewport.
        for (const node of record.addedNodes) if (node instanceof Element) added.add(node);
      }

      if (!changed.size) return;

      // U2580a: a closed layer leaves no slot of its bars for a frame; only the rescan waits.
      prune();
      scanning ||= requestAnimationFrame(scan);
    });

    observer.observe(root, { childList: true, subtree: true });
    roots.set(root, observer);

    const updateField = (event: Event) => {
      const target = event.composedPath()[0];

      // Textarea values bypass DOM observers. Forcing unchanged geometry would
      // mutate the sibling thumbs during every keystroke of a fitting draft.
      if (!(target instanceof HTMLTextAreaElement)) return;
      const entry = entries.get(target);

      if (entry && (entry.width !== target.scrollWidth || entry.height !== target.scrollHeight)) {
        entry.width = target.scrollWidth;
        entry.height = target.scrollHeight;
        entry.bars.update(true);
      }
    };

    root.addEventListener("input", updateField, true);
    discover(root);
  };

  doc.documentElement.setAttribute("data-scrollbars", "");
  observe(doc);
  doc.defaultView?.addEventListener("resize", () => {
    discover(doc);
    flush();
  });
};
