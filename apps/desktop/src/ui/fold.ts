import { animate as motionAnimate, animateLayout as motionLayout } from "motion";
import { durationMs, easingOutCurve } from "./reorderMotion";
import { createRoot, createEffect, type Accessor } from "solid-js";

const folds = '[data-slot="tree-item"][data-branch], [data-slot="tree-indicator"], [data-slot="collapsible-trigger"], [data-group-toggle], .rail-chevron, .rail-group-chevron, .section-head, [data-fold]';

const bodies = '[data-slot="tree-group"], [data-slot="collapsible-panel"], .shelf-group-body, .todo-group-body, .todo-group-content, .pad-fold-list, .rail-section .rail-row, .rail-fold';

const tag = "data-layout";

const movedBy = (control: Element, scope: Element): readonly Element[] => {
  const moved: Element[] = [control.closest(".shelf-row") ?? control];

  for (let at = control; at !== scope && at.parentElement; at = at.parentElement) {
    for (let next = at.nextElementSibling; next; next = next.nextElementSibling) if (!next.matches('[hidden]')) moved.push(next);
  }

  return moved;
};

const turning = "data-fold-motion";

type Session = { scope: Element };

type Shown = { body: HTMLElement; parent: Element; next: Node | null; rect: DOMRect; opacity: number };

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
  let region: Element | null = null;

  for (let at = from.parentElement; at; at = at.parentElement) {
    if (!/auto|scroll/.test(getComputedStyle(at).overflowY)) continue;
    region = at;

    if (at.scrollHeight > at.clientHeight) break;
  }

  return region ?? from.closest('[role="tree"], section') ?? from.ownerDocument.body;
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

    const leaving = new Map<HTMLElement, () => void>();

    const leave = ({ body, parent, next, rect, opacity }: Shown) => {
      const unmounted = !body.isConnected;

      if (unmounted ? !parent.isConnected : !body.hidden) return;
      const inert = body.hasAttribute("inert");
      const aria = body.getAttribute("aria-hidden");
      body.setAttribute("inert", "");
      body.setAttribute("aria-hidden", "true");

      body.removeAttribute(tag);

      for (const row of body.querySelectorAll(`[${tag}]`)) row.removeAttribute(tag);
      Object.assign(body.style, { position: "fixed", top: "0", left: "0", width: `${rect.width}px`, height: `${rect.height}px`, margin: "0", pointerEvents: "none" });

      if (unmounted) parent.insertBefore(body, next?.parentNode === parent ? next : null);
      else body.hidden = false;
      const origin = body.getBoundingClientRect();
      Object.assign(body.style, { top: `${rect.top - origin.top}px`, left: `${rect.left - origin.left}px` });
      const fading = animate(body, { opacity: [opacity, 0] }, { duration: seconds, ease });

      const end = () => {
        clearTimeout(timer);
        leaving.delete(body);
        fading?.cancel();

        if (unmounted) return body.remove();
        Object.assign(body.style, Object.fromEntries(["position", "top", "left", "width", "height", "margin", "pointerEvents", "opacity"].map(name => [name, ""])));

        if (!inert) body.removeAttribute("inert");

        if (aria === null) body.removeAttribute("aria-hidden");
        else body.setAttribute("aria-hidden", aria);

        body.hidden = !body.hasAttribute("data-open");
      };

      const timer = setTimeout(end, seconds * 1000);
      leaving.set(body, end);
    };

    const press = (event: MouseEvent) => {
      if (event.detail === 0 || event.button !== 0) return;

      const origin = event.composedPath()[0];
      const control = origin instanceof Element ? origin.closest(folds) : null;

      if (!control || control.closest(':disabled, [aria-disabled="true"]')) return;
      const scope = scrollRegion(control);
      const faded = new Map([...leaving.keys()].map(body => [body, Number(getComputedStyle(body).opacity)]));

      for (const end of leaving.values()) end();
      const open = () => [...scope.querySelectorAll<HTMLElement>(bodies)].filter(body => !body.hidden);
      const before = new Set(open());

      const arrive = (options: { duration: number; ease?: Ease }) => {
        const arrived = open().filter(body => !before.has(body));

        for (const body of arrived) if (!arrived.some(each => each !== body && each.contains(body))) animate(body, { opacity: [faded.get(body) ?? 0, 1] }, options);
      };

      if (reduced()) {
        void settled(scope).then(() => arrive({ duration: fade }));

        return;
      }

      const retargeting = running?.scope === scope;

      if (running && !retargeting) clear(running.scope);
      scope.setAttribute(turning, "");

      for (const block of movedBy(control, scope)) block.setAttribute(tag, "position");
      const session: Session = { scope };
      running = session;
      const shown: Shown[] = [...before].flatMap(body => body.parentElement ? [{ body, parent: body.parentElement, next: body.nextSibling, rect: body.getBoundingClientRect(), opacity: Number(getComputedStyle(body).opacity) }] : []);
      const pressed = control.getBoundingClientRect().top;

      const hold = () => {
        if (!control.isConnected || scope === doc.body) return;
        const drift = control.getBoundingClientRect().top - pressed;

        if (drift) scope.scrollTop += drift;
      };

      let changed = false;

      void animateLayout(scope, () => settled(scope).then(did => {
        changed = did;

        if (!did) return;
        hold();
        arrive({ duration: seconds, ease });

        for (const each of shown) {
          if (each.body.isConnected && !each.body.hidden && each.body.hasAttribute("data-closed")) {
            const watch = new MutationObserver(() => { if (each.body.hidden || !each.body.isConnected) { watch.disconnect(); leave(each); } });
            watch.observe(each.body, { attributes: true, attributeFilter: ["hidden"] });
            watch.observe(each.parent, { childList: true });
            setTimeout(() => watch.disconnect(), 200);
          } else leave(each);
        }
      }), { duration: seconds, ease }).then(group => {
        if (!changed) {
          if (running === session) { running = null; clear(scope); }

          return;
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
