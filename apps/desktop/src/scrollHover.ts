import { makeEventListener } from "@solid-primitives/event-listener";
import { OverlayScrollbars } from "overlayscrollbars";
import type { OverlayScrollbars as Scrollbars } from "overlayscrollbars";
import scrollbarStyles from "./scrollbar.css?inline";
import overlayStyles from "overlayscrollbars/styles/overlayscrollbars.css?inline";
import "overlayscrollbars/styles/overlayscrollbars.css";

const IDLE_MS = 500;

const idle = new WeakMap<Element, { timer: ReturnType<typeof setTimeout>; until: number }>();

export const showScrollbars = (element: HTMLElement): void => {
  const until = performance.now() + IDLE_MS;
  const pending = idle.get(element);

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

export const trackScrollbars = (doc: Document): void => {
  const entries = new Map<HTMLElement, { start: () => Scrollbars; bars: Scrollbars | undefined; slot: HTMLElement; width: number; height: number }>();
  const roots = new Map<Document | ShadowRoot, MutationObserver>();

  const place = (element: HTMLElement, slot: HTMLElement) => {
    const hidden = !element.checkVisibility() || !element.clientWidth || !element.clientHeight;

    if (slot.hidden !== hidden) slot.hidden = hidden;

    if (hidden) return;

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

      if ((!x && !y) || style.scrollbarWidth === "none") continue;

      const slot = doc.createElement("div");

      slot.className = "scrollbar-slot";
      slot.setAttribute("aria-hidden", "true");
      element.parentNode?.appendChild(slot);

      const start = () => OverlayScrollbars({ target: element, elements: { viewport: element }, scrollbars: { slot } }, {
        overflow: { x: x ? "scroll" : "hidden", y: y ? "scroll" : "hidden" },
        scrollbars: { theme: "app-scrollbar", autoHide: "scroll", autoHideDelay: IDLE_MS, autoHideSuspend: false, dragScroll: true, clickScroll: false },
      });

      const bars = element.matches("[role=listbox]") ? undefined : start();

      entries.set(element, { start, bars, slot, width: element.scrollWidth, height: element.scrollHeight });
      resize.observe(element);
      place(element, slot);
    }
  };

  const prune = () => {
    for (const [element, { bars, slot }] of entries) {
      if (element.isConnected) continue;

      resize.unobserve(element);
      bars?.destroy();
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

      if (moved.length) flush(moved);
    };

    const observer = new MutationObserver((records) => {
      for (const record of records) {
        if (record.target instanceof Element && record.target.closest(".scrollbar-slot, .os-size-observer, .os-trinsic-observer, .xterm")) continue;

        changed.add(record.target);

        for (const node of record.addedNodes) if (node instanceof Element) added.add(node);
      }

      if (!changed.size) return;

      prune();
      scanning ||= requestAnimationFrame(scan);
    });

    observer.observe(root, { childList: true, subtree: true });
    roots.set(root, observer);

    const updateField = (event: Event) => {
      const target = event.composedPath()[0];

      if (!(target instanceof HTMLTextAreaElement)) return;
      const entry = entries.get(target);

      if (entry && (entry.width !== target.scrollWidth || entry.height !== target.scrollHeight)) {
        entry.width = target.scrollWidth;
        entry.height = target.scrollHeight;
        entry.bars?.update(true);
      }
    };

    const startBars = ({ target }: Event) => {
      const entry = target instanceof HTMLElement ? entries.get(target) : undefined;

      if (entry) entry.bars ??= entry.start();
    };

    root.addEventListener("input", updateField, true);
    makeEventListener(root, "scroll", startBars, { capture: true });
    discover(root);
  };

  doc.documentElement.setAttribute("data-scrollbars", "");
  observe(doc);
  doc.defaultView?.addEventListener("resize", () => {
    discover(doc);
    flush();
  });
};
