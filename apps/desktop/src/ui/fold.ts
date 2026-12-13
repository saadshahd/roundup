import { animate as motionAnimate, animateLayout as motionLayout } from "motion";
import { durationMs, easingOutCurve } from "./reorderMotion";
import { createRoot, createEffect, type Accessor } from "solid-js";

const folds = '[data-slot="tree-item"][data-branch], [data-slot="tree-indicator"], [data-slot="collapsible-trigger"], [data-group-toggle], .rail-chevron, .rail-group-chevron, .section-head, [data-fold]';

const movers = '[role="treeitem"], .rail-row, .todo-row, .pad-fold';

const bodies = '[data-slot="tree-group"], [data-slot="collapsible-panel"], .shelf-group-body, .todo-group-body, .todo-group-content, .pad-fold-list';

const tag = "data-layout";

const turning = "data-fold-motion";

type Session = { scope: Element };

type Leaving = { body: HTMLElement; parent: Element; next: Node | null; rect: DOMRect };

export type FoldEngine = {
  animate: (element: Element, keyframes: Record<string, string[] | number[]>, options: { duration: number; ease?: Ease }) => { cancel: () => void } | void;
  animateLayout: (scope: Element, update: () => Promise<void>, options: { duration: number; ease: Ease }) => Promise<{ finished: Promise<void> }>;
};

type Ease = [number, number, number, number];

export const motion: FoldEngine = {
  animate: (element, keyframes, options) => motionAnimate(element, keyframes, options),
  animateLayout: async (scope, update, options) => {
    const group = await motionLayout(scope, update, options);

    return { finished: Promise.resolve(group).then(() => undefined) };
  },
};

const scrollRegion = (from: Element): Element => {
  for (let at = from.parentElement; at; at = at.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(at).overflowY) && at.scrollHeight > at.clientHeight) return at;
  }

  return from.closest('[role="tree"], section') ?? from.ownerDocument.body;
};

export function foldMotion(doc: Document, reduced: Accessor<boolean>, { animate, animateLayout }: FoldEngine = motion): () => void {
  return createRoot(dispose => {
    let seconds = 0;
    let fade = 0;
    let ease: Ease = [0, 0, 0, 0];
    let running: Session | null = null;

    createEffect(reduced, () => {
      seconds = durationMs("--duration-layout", doc.documentElement) / 1000;
      fade = durationMs("--duration-reduced", doc.documentElement) / 1000;
      ease = easingOutCurve(doc.documentElement);
    });

    const settled = (scope: Element) => new Promise<boolean>(resolve => {
      const watch = new MutationObserver(() => { watch.disconnect(); queueMicrotask(() => queueMicrotask(() => resolve(true))); });
      watch.observe(scope, { subtree: true, childList: true, attributes: true });
      setTimeout(() => { watch.disconnect(); resolve(false); }, 50);
    });

    const clear = (scope: Element) => {
      scope.removeAttribute(turning);

      for (const row of scope.querySelectorAll(`[${tag}]`)) row.removeAttribute(tag);
    };

    const leave = (body: HTMLElement, parent: Element, next: Node | null, rect: DOMRect) => {
      const unmounted = !body.isConnected;

      if (unmounted ? !parent.isConnected : !body.hidden) return;
      const inert = body.hasAttribute("inert");
      const aria = body.getAttribute("aria-hidden");
      const placed = { position: "fixed", top: `${rect.top}px`, left: `${rect.left}px`, width: `${rect.width}px`, height: `${rect.height}px`, margin: "0", pointerEvents: "none" };
      body.setAttribute("inert", "");
      body.setAttribute("aria-hidden", "true");
      Object.assign(body.style, placed);

      if (unmounted) parent.insertBefore(body, next?.parentNode === parent ? next : null);
      else body.hidden = false;
      const fading = animate(body, { opacity: [1, 0] }, { duration: seconds, ease });

      setTimeout(() => {
        fading?.cancel();

        if (unmounted) return body.remove();
        Object.assign(body.style, Object.fromEntries([...Object.keys(placed), "opacity"].map(name => [name, ""])));

        if (!inert) body.removeAttribute("inert");

        if (aria === null) body.removeAttribute("aria-hidden");
        else body.setAttribute("aria-hidden", aria);

        body.hidden = !body.hasAttribute("data-open");
      }, seconds * 1000);
    };

    const press = (event: MouseEvent) => {
      if (event.detail === 0 || event.button !== 0) return;

      const origin = event.composedPath()[0];
      const control = origin instanceof Element ? origin.closest(folds) : null;

      if (!control || control.closest(':disabled, [aria-disabled="true"]')) return;
      const scope = scrollRegion(control);

      if (reduced()) {
        void settled(scope).then(() => {
          for (const body of scope.querySelectorAll<HTMLElement>(bodies)) if (body.hasAttribute("data-open")) animate(body, { opacity: [0, 1] }, { duration: fade });
        });

        return;
      }

      const retargeting = running?.scope === scope;

      if (running && !retargeting) clear(running.scope);
      scope.setAttribute(turning, "");

      for (const row of scope.querySelectorAll(movers)) row.setAttribute(tag, "position");
      const session: Session = { scope };
      running = session;
      const known = new Set(scope.querySelectorAll<HTMLElement>(bodies));
      const before: Leaving[] = [...known].flatMap(body => body.parentElement ? [{ body, parent: body.parentElement, next: body.nextSibling, rect: body.getBoundingClientRect() }] : []);
      const pressed = control.getBoundingClientRect().top;

      const hold = () => {
        if (!control.isConnected || scope === doc.body) return;
        const drift = control.getBoundingClientRect().top - pressed;

        if (drift) scope.scrollTop += drift;
      };

      let changed = false;

      void animateLayout(scope, () => settled(scope).then(did => {
        changed = did;

        if (did) hold();
      }), { duration: seconds, ease }).then(group => {
        if (!changed) {
          if (running === session) { running = null; clear(scope); }

          return;
        }

        if (!retargeting) for (const body of scope.querySelectorAll<HTMLElement>(bodies)) if (!known.has(body)) animate(body, { opacity: [0, 1] }, { duration: seconds, ease });

        for (const { body, parent, next, rect } of before) {
          if (body.isConnected && !body.hidden && body.hasAttribute("data-closed")) {
            const watch = new MutationObserver(() => { if (body.hidden || !body.isConnected) { watch.disconnect(); leave(body, parent, next, rect); } });
            watch.observe(body, { attributes: true, attributeFilter: ["hidden"] });
            watch.observe(parent, { childList: true });
            setTimeout(() => watch.disconnect(), 200);
          } else leave(body, parent, next, rect);
        }

        void group.finished.finally(() => {
          if (running !== session) return;
          running = null;
          clear(scope);
        });
      });
    };

    // listener-owner: a capture-phase press must run before the control's own handler; the cleanup below removes it.
    doc.addEventListener("click", press, true);

    return () => { doc.removeEventListener("click", press, true); running = null; dispose(); };
  });
}
