import "./styles.css";

import type { JSX } from "@solidjs/web";
import type { Tokens } from "marked";
import { lazyOnIdle } from "../app/idleChunks";
import { createEffect, createSignal, For, Loading, onCleanup, Show, untrack, type Accessor } from "solid-js";
import { createEventListener } from "@solid-primitives/event-listener";
import { animate } from "motion";
import { DrawerExpandContext } from "../drawer/DrawerHost";
import { Icon } from "../ink/Icon";
import { appSettings } from "../settings/preferences";
import { createCut } from "../ink/Tip";
import { Collapsible } from "../ui/Collapsible";
import { Tip, type Trigger } from "../ui/Tip";
import { durationMs, easingOutCurve } from "../ui/reorderMotion";
import { copy } from "./copy";
import { stepOfHeading, walkSteps, type WalkStep } from "./walkSteps";
import type { walkStorage } from "./walkStorage";
import type { PadEditorHandle } from "./PadRichEditor";

const PadRichEditor = lazyOnIdle("pad.editor", () => import("./PadRichEditor").then(module => module.default));

/** Below this pane width the outline and a step column do not fit side by side, so the outline folds into one row (PW8). */
const SIDE_BY_SIDE = 720;

/** U8081: how far from a side of the step area the strip reaches, in px. */
const STRIP = 64;

/** U8080a: a heading's inline tokens as the Pad draws them; a link shows its words only. */
const Marks = (props: { marks: readonly Tokens.Generic[] }) => <For each={props.marks}>{token => {
  const inner = () => token.tokens ? <Marks marks={token.tokens} /> : token.text ?? token.raw;

  if (token.type === "codespan") return <code class="walk-code">{token.text}</code>;

  if (token.type === "strong") return <strong>{inner()}</strong>;

  if (token.type === "em") return <em>{inner()}</em>;

  if (token.type === "del") return <del>{inner()}</del>;

  return inner();
}}</For>;

/** A row is a plain button until its title measures cut; only then does a Tip wrap it, so the outline's first render builds no tooltip for a title that fits. The Tip stays once mounted, whatever the width later. */
const Row = (props: { step: WalkStep; done: boolean; current: boolean; onPick: () => void }) => {
  const [ref, cut] = createCut();
  const [tipped, setTipped] = createSignal(false);

  createEffect(cut, isCut => { if (isCut) setTipped(true); });

  const button = (trigger?: Trigger) => (
    <button {...trigger?.()} type="button" data-button="quiet" data-wrap class="walk-item" data-done={props.done ? "" : undefined} aria-current={props.current ? "step" : undefined} onClick={props.onPick}>
      <span class="walk-mark" aria-hidden="true"><Show when={props.done}><Icon name="check" /></Show></span>
      <span class="walk-item-title" ref={ref}><Marks marks={props.step.marks} /></span>
    </button>
  );

  return <Show when={tipped()} fallback={button()}><Tip kind="changing" text={props.step.title}>{trigger => button(trigger)}</Tip></Show>;
};

/** U8081: which strip of the step area a point falls in; the left strip exists only after step 1 and the right one only before the last. */
const stripSide = (event: MouseEvent, area: HTMLElement, hasBack: boolean, hasNext: boolean) => {
  const box = area.getBoundingClientRect();

  if (event.clientX - box.left < STRIP) return hasBack ? "left" : null;

  return hasNext && box.right - event.clientX < STRIP ? "right" : null;
};

/** U8081: a chevron in a strip of the step area; on the last step the Finish check mark sits at the end of the step heading, clear of the text. */
const Arrow = (props: { at: "left" | "right"; label: string; keyName: string; shown: boolean; finish?: boolean; onFocus: (at: "left" | "right" | null) => void; onPress: () => void }) => (
  <Tip kind="changing" text={`${props.label} (${props.keyName})`}>
    {trigger => (
      <button {...trigger({ onFocusIn: () => props.onFocus(props.at), onFocusOut: () => props.onFocus(null) })} type="button" class="walk-arrow" data-side={props.at} data-shown={props.shown || props.finish ? "" : undefined} data-finish={props.finish ? "" : undefined} aria-label={props.label} onClick={props.onPress}>
        <Icon name={props.finish ? "check" : props.at} />
      </button>
    )}
  </Tip>
);

/** PW1 to PW6: a Pad read one top-level step at a time, forward and back, read-only. `onFinish` runs once per finish; the caller decides where focus goes (PW5). */
export const Walk = (props: { name: string; /** PK10: the Pad's Home, where a block's Message goes when no `agent:` line names a Door. */ home?: string | null; text: string; storage: ReturnType<typeof walkStorage>; reducedMotion: Accessor<boolean>; onFinish: () => void; /** PW11: opens at the step holding this heading, else at the saved step. */ heading?: string | undefined; /** PW12: a step to open at, ahead of the heading and the saved step. */ at?: number | undefined; /** PW2: opened by a walk link, whose Finish sends the sender's Message; a one-step walk opened without one shows no walk chrome (U8081c). */ linked?: boolean; /** PW12: the walk's Edit key. */ onEdit?: () => void }) => {
  const steps = untrack(() => walkSteps(props.text, props.name));
  const last = steps.length - 1;
  const stepAt = (at: number) => steps[at] ?? steps[last] ?? { title: props.name, text: props.text, marks: [{ type: "text", raw: props.name, text: props.name }] };
  const saved = untrack(() => props.storage.read()?.[props.name]);
  const opened = untrack(() => props.at ?? (props.heading === undefined ? -1 : stepOfHeading(steps, props.heading)));
  const [index, setIndex] = createSignal(Math.min(Math.max(opened >= 0 ? opened : (saved ?? 1) - 1, 0), last));
  let root: HTMLElement | undefined;
  let slide: HTMLDivElement | undefined;
  let body: HTMLDivElement | undefined;
  const [bodyEl, setBodyEl] = createSignal<HTMLDivElement>();
  let editor: PadEditorHandle | undefined;
  let motion: { stop: () => void } | undefined;
  let finished = false;
  const [folded, setFolded] = createSignal(false);
  const [listOpen, setListOpen] = createSignal(false);
  const [more, setMore] = createSignal(false);
  const [above, setAbove] = createSignal(false);

  // PW10: the fade shows while more of the step lies below the scroll position.
  // The editor's own surface scrolls inside the body; before it mounts the body is the scroller.
  const scroller = () => body?.querySelector<HTMLElement>(".pad-editor") ?? body;

  const measure = () => {
    const el = scroller();

    setMore(!!el && el.scrollHeight - el.scrollTop - el.clientHeight > 1);
    setAbove(!!el && el.scrollTop > 1);
  };

  createEventListener(bodyEl, "scroll", measure, { capture: true });

  let sizeObserver: ResizeObserver | undefined;

  const watch = (el: HTMLElement) => {
    if (typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(() => { setFolded((el.clientWidth || Infinity) < SIDE_BY_SIDE); measure(); });

    sizeObserver = observer;
    queueMicrotask(() => {
      observer.observe(el);

      if (body) observer.observe(body);
    });
  };

  onCleanup(() => sizeObserver?.disconnect());

  const remember = (step: number | null) => {
    const all = { ...props.storage.read() };

    if (step === null) delete all[props.name];
    else all[props.name] = step;

    void props.storage.write(all);
  };

  if (opened >= 0) untrack(() => remember(Math.min(opened, last) + 1));

  // A Back that leaves at step 1 takes focus with it; the walk takes it back, so the keys keep working.
  // The first run draws a step already at the top: writing scrollTop there forces a layout in the middle of the open (R9119a).
  let drawn = false;

  createEffect(() => stepAt(index()).text, text => {
    editor?.setText(text);

    const el = scroller();

    if (el && drawn) el.scrollTop = 0;
    drawn = true;
    queueMicrotask(measure);
  });
  // The focus() forces a style recalculation of the whole window; it waits for the frame that paints the step (R9119a).
  createEffect(index, () => {
    requestAnimationFrame(() => setTimeout(() => { if (root?.isConnected && !root.contains(document.activeElement)) root.focus({ preventScroll: true }); }));
  });
  onCleanup(() => motion?.stop());

  const go = (to: number) => {
    const from = index();

    if (to < 0 || to > last || to === from) return;
    // A key pressed mid-change shows its step at once: the running change ends where it is.
    motion?.stop();
    setIndex(to);
    remember(to + 1);

    if (props.reducedMotion() || !slide) return;

    const tokens = getComputedStyle(slide);
    // M11: the walk's one change reads its distance, time and curve from Tokens where it draws.
    const seconds = durationMs("--duration-layout", slide) / 1000;
    const shift = Number.parseFloat(tokens.getPropertyValue("--space-4"));

    if (!(seconds > 0)) return;
    // The step moves on `x`, which Motion leaves as `transform: none` at rest; a leftover `translateX(0px)` kept the step a layer of its own, and WKWebView drew the head's part of it black once PW10's fade dropped at the end of the scroll.
    motion = animate(slide, { opacity: [0, 1], x: [to > from ? shift : -shift, 0] }, { duration: seconds, ease: easingOutCurve(slide) });
  };

  const finish = () => {
    if (finished) return;
    finished = true;
    remember(null);
    props.onFinish();
  };

  const next = () => (index() === last ? finish() : go(index() + 1));

  /** PW12: E opens the editor. */
  const editKey = (event: KeyboardEvent, onButton: boolean) => {
    if (event.key.toLowerCase() !== "e" || !props.onEdit || onButton) return false;

    props.onEdit();

    return true;
  };

  const stepKey = (event: KeyboardEvent, onButton: boolean) => {
    if (event.key === "ArrowRight" && index() < last) go(index() + 1);
    else if (event.key === "ArrowLeft") go(index() - 1);
    else if (event.key === "Enter" && index() === last && !onButton) finish();
    else return false;

    return true;
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;

    const onButton = event.target instanceof Element && event.target.closest("button") !== null;

    if (editKey(event, onButton) || stepKey(event, onButton)) event.preventDefault();
  };

  const bare = () => steps.length === 1 && !props.linked;
  const [side, setSide] = createSignal<"left" | "right" | null>(null);
  const [focused, setFocused] = createSignal<"left" | "right" | null>(null, { ownedWrite: true });

  const onTextLine = (event: MouseEvent, target: Element) => {
    if (!body?.contains(target) || target === body) return false;

    const range = document.createRange();

    range.selectNodeContents(target);

    return [...range.getClientRects()].some(box => event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom);
  };

  const onStripClick = (event: MouseEvent) => {
    const target = event.target;

    if (!(event.currentTarget instanceof HTMLElement) || !(target instanceof Element) || target.closest("a, button, input, textarea, [contenteditable=true]") || !window.getSelection()?.isCollapsed) return;

    const scrolled = scroller();

    if (scrolled && target === scrolled && event.clientX >= scrolled.getBoundingClientRect().left + scrolled.clientWidth) return;

    if (onTextLine(event, target)) return;

    const at = stripSide(event, event.currentTarget, index() > 0, index() < last);

    if (at === "left") go(index() - 1);
    else if (at === "right") next();
  };

  const outline = () => (
    <div class="walk-steps">
      <For each={steps}>{(step, at) => <Row step={step} done={at() < index()} current={at() === index()} onPick={() => { go(at()); setListOpen(false); }} />}</For>
    </div>
  );

  return (
    <section class="walk" ref={el => { root = el; watch(el); }} tabindex="-1" aria-label={props.name} data-walk data-step={index() + 1} data-steps={steps.length} data-folded={folded() ? "" : undefined} data-bare={bare() ? "" : undefined} onKeyDown={onKeyDown}>
      <Show when={!bare()}><nav class="walk-outline" aria-label={copy.walkOutline}>
        <Show when={folded()} fallback={outline()}>
          <Collapsible.Root open={listOpen()} onOpenChange={open => setListOpen(open)}>
            <Collapsible.Trigger data-button="quiet" class="walk-fold">{copy.walkFolded(index() + 1, steps.length)}<Marks marks={stepAt(index()).marks} /></Collapsible.Trigger>
            <Collapsible.Content>{outline()}</Collapsible.Content>
          </Collapsible.Root>
        </Show>
      </nav></Show>
      <div class="walk-main" data-pad-width={appSettings().padWidth} onPointerMove={event => setSide(stripSide(event, event.currentTarget, index() > 0, index() < last))} onPointerLeave={() => setSide(null)} onClick={onStripClick}>
        <div class="walk-step" ref={slide}>
          <Show when={!bare()}><header class="walk-head">
            <h2 class="walk-title"><Marks marks={stepAt(index()).marks} /></h2>
            <Show when={index() === last}><Arrow at="right" finish label={copy.walkFinish} keyName="Enter" shown onFocus={setFocused} onPress={next} /></Show>
          </header></Show>
          <div class="walk-body pad-body" ref={el => { body = el; setBodyEl(el); }} data-more={more() ? "" : undefined} data-above={above() ? "" : undefined}>
            <DrawerExpandContext value={null}><Loading>
              <PadRichEditor label={props.name} source={{ name: props.name, home: props.home ?? null, pad: true }} text={stepAt(index()).text} readonly onChange={() => {}} onText={() => {}} onBlur={() => {}} onReady={ready => { editor = ready; ready.setText(stepAt(index()).text); queueMicrotask(measure); }} />
            </Loading></DrawerExpandContext>
          </div>
        </div>
        <Show when={index() > 0}><Arrow at="left" label={copy.back} keyName="←" shown={side() === "left" || focused() === "left"} onFocus={setFocused} onPress={() => go(index() - 1)} /></Show>
        <Show when={!bare() && index() < last}><Arrow at="right" label={copy.walkNext} keyName="→" shown={side() === "right" || focused() === "right"} onFocus={setFocused} onPress={next} /></Show>
      </div>
    </section>
  );
};
