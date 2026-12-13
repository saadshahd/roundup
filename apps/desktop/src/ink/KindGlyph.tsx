import { animate } from "motion";
import { createEffect, createMemo, createSignal, onCleanup, Show, untrack, useContext, type Accessor } from "solid-js";
import { createReducedMotion, ReducedMotionContext } from "../app/reducedMotion";
import { copy } from "./copy";
import type { Kind } from "@contracts/Kind";
import { curveOf, durationMs } from "../ui/reorderMotion";
import { glyphOf, hasInk } from "./glyph";

/** U401: one 12 px circle on the 16 px box; the more a Kind asks of the user, the more of it is filled. The marks inside a disc are `--ground`. */
const DRAWINGS = {
  ring: () => null,
  barred: () => <path d="M2 8h12" />,
  quarter: () => <path d="M8 8V2A6 6 0 0 1 14 8Z" fill="currentColor" stroke="none" />,
  disc: () => <circle cx="8" cy="8" r="3.5" fill="currentColor" stroke="none" />,
  cross: () => <path d="M5.5 5.5l5 5m0-5l-5 5" stroke="var(--ground)" fill="none" />,
  check: () => <path d="M5 8.2l2.2 2.2L11 6" stroke="var(--ground)" fill="none" />,
};

export const LABELS: Record<Kind, string> = { error: copy.error, "needs-you": copy.needsYouGlyph, blocked: copy.blocked, working: copy.working, idle: copy.idle, done: copy.done };

const SOLID = new Set(["cross", "check"]);

/** M9/M10: the working arc turns by turning the whole `<svg>`. The ring is a circle about the box's centre, so only the arc shows the turn, and an HTML-level box turns on the compositor, where an SVG child repaints and relays out its page every frame. An outgoing mark keeps its displayed angle in `frozen`. */
const Mark = (props: { kind: Kind; frozen?: string; reduced: Accessor<boolean>; ref?: (svg: SVGSVGElement) => void; class?: string }) => {
  // U3800d: a redraw hands the Glyph a fresh row; only a different drawing replaces the marks inside.
  const drawing = createMemo(() => glyphOf(props.kind).drawing);
  let svg!: SVGSVGElement;

  createEffect(
    () => ({ turning: drawing() === "quarter", frozen: props.frozen, still: props.reduced() }),
    ({ turning, frozen, still }) => {
      if (!turning) return;

      if (frozen !== undefined) {
        svg.style.transform = frozen;

        return;
      }

      const seconds = durationMs("--duration-working") / 1000;

      if (still || !(seconds > 0)) return;

      const turn = animate(svg, { transform: ["rotate(0deg)", "rotate(360deg)"] }, { duration: seconds, ease: curveOf("--easing-working"), repeat: Infinity });

      return () => turn.cancel();
    }
  );

  return (
  <svg ref={element => { svg = element; props.ref?.(element); }} class={props.class ?? "kind-mark"} viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" fill={SOLID.has(drawing()) ? "currentColor" : "none"} stroke="currentColor"
    stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
    <circle cx="8" cy="8" r="6" />
    {DRAWINGS[drawing()]()}
  </svg>
  );
};

/** M9: a Kind change on a mounted Glyph crossfades over the 150 ms fade preset; the latest Kind wins and the old mark is inert. */
export const KindGlyph = (props: { kind: Kind; decorative?: boolean; label?: string; class?: string }) => {
  const reduced = useContext(ReducedMotionContext) ?? (window.matchMedia ? createReducedMotion(query => window.matchMedia(query)) : () => true);
  const [leaving, setLeaving] = createSignal<{ kind: Kind; from: number; turn: string }>();
  let current: SVGSVGElement | undefined;
  let outgoing: HTMLElement | undefined;
  let running: { cancel(): void }[] = [];
  let shown = untrack(() => props.kind);

  const stop = () => { running.forEach(animation => animation.cancel()); running = []; };

  // A computation runs before Solid redraws the Mark, so the turning `<svg>` still shows its angle to read.
  // The memo passes on only a different Kind: a redraw that hands the same Kind again starts no fade and reads no style.
  const changed = createMemo(() => props.kind);

  createEffect(
    () => {
      const kind = changed();

      // A redraw re-reads the prop for every Glyph; only a different Kind is a change to fade.
      if (kind === shown) return undefined;

      // Read what is on screen before the running fade is cancelled, so an interrupted fade continues from it.
      const from = current ? parseFloat(getComputedStyle(current).opacity) || 1 : 1;
      const turn = current && glyphOf(shown).drawing === "quarter" ? getComputedStyle(current).transform : "none";

      return { kind, from, turn, still: untrack(reduced) };
    },
    change => {
      if (!change) return;

      const previous = shown;

      shown = change.kind;
      stop();
      setLeaving(change.still ? undefined : { kind: previous, from: change.from, turn: change.turn });
    },
    { defer: true }
  );

  createEffect(
    () => [leaving(), reduced()] as const,
    ([mark, reduce]) => {
      if (reduce) {
        stop();
        setLeaving(undefined);

        return;
      }

      if (!mark || !outgoing || !current) return;

      // Read only when a crossfade runs: a style read in every mounted glyph's first effect forces a style recalculation per row.
      const seconds = durationMs("--duration-reduced") / 1000;

      if (!(seconds > 0)) return setLeaving(undefined);
      // Opaque marks stacked: an eased pair keeps the combined Glyph from dimming at the midpoint.
      const fades = [animate(current, { opacity: [0, 1] }, { duration: seconds, ease: curveOf("--easing-glyph-in") }), animate(outgoing, { opacity: [mark.from, 0] }, { duration: seconds, ease: curveOf("--easing-glyph-out") })];

      running = fades;
      void fades[1]!.then(() => { if (running === fades) { setLeaving(undefined); running = []; } }, () => {});
    },
    { defer: true }
  );

  onCleanup(stop);

  return (
    <span class={["glyph", hasInk(glyphOf(props.kind)) && "ink", props.class].filter(Boolean).join(" ")} data-state={props.decorative ? undefined : ""} data-tone={glyphOf(props.kind).tone} data-drawing={glyphOf(props.kind).drawing}
      role={props.decorative ? undefined : "img"} aria-label={props.decorative ? undefined : (props.label ?? LABELS[props.kind])} aria-hidden={props.decorative ? "true" : undefined}>
      <Mark kind={props.kind} reduced={reduced} ref={svg => { current = svg; }} />
      <Show when={leaving()} keyed>{mark => (
        <span ref={el => { outgoing = el; }} class={["kind-mark-leaving", hasInk(glyphOf(mark.kind)) && "ink"].filter(Boolean).join(" ")} data-tone={glyphOf(mark.kind).tone}>
          <Mark kind={mark.kind} frozen={mark.turn} reduced={() => true} />
        </span>
      )}</Show>
    </span>
  );
};
