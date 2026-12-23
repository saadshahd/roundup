import { createMaximiseSlide } from "../ui/slideLifetime";
import Maximize from "@lucide/solid/icons/maximize";
import Minimize from "@lucide/solid/icons/minimize";
import X from "@lucide/solid/icons/x";
import { IconButton } from "../ui/IconButton";
import { activationSource } from "../keys/registry";
import type { ActivationSource } from "../keys/registry";
import { triage } from "../todos/triage";
import { copy } from "./copy";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createMemo, createSignal, onCleanup, onSettled, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ResizeEdge } from "../resize/ResizeEdge";
import { setShelfSliding } from "../shelf/sliding";
import { unmountDeferred } from "../state/viewHold";
import { setResizeDragging } from "../resize/dragging";
import type { Widths } from "../resize/widths";
import { bindSurface } from "../state/surfaceStack";
import { createCentreRide, railView } from "../rail/slide";
import { provideFocusTarget } from "../keys/focus";
import { RailToggle } from "../rail/RailToggle";

const StripHead = (props: { toggle: { collapsed: boolean; onToggle: () => void } | undefined }) => (
  <Show when={props.toggle}>{(toggle) => <div class="rail-strip-head"><RailToggle collapsed onToggle={toggle().onToggle} /></div>}</Show>
);

export type ShelfPlacement = { open: boolean; peeking?: boolean; covering?: boolean; rendered: boolean; shown: boolean; animated: boolean; keyed?: boolean; folding?: boolean; maximised?: boolean; onMaximise?: (source: ActivationSource) => void; reducedMotion?: boolean; onClose?: (source?: ActivationSource) => void; onSettle: () => void; attach?: (element: HTMLElement) => void; sliding?: boolean };

const SETTLED: ShelfPlacement = { open: true, rendered: true, shown: true, animated: false, onSettle: () => {} };

const shelfStateOf = (placement: ShelfPlacement) => placement.open ? "open" : placement.peeking ? "peek" : "closed";

const shelfFocusOf = (focus: Element | null): Element | null =>
  focus?.closest(".shelf") && !focus.closest("input, textarea, select, [contenteditable], [role=dialog], [role=menu]") ? focus : null;

export const Layout = (props: {
  header: JSX.Element;
  tabs?: JSX.HTMLAttributes<HTMLDivElement>;
  busy?: boolean;
  rail: JSX.Element;
  railStrip?: JSX.Element;
  railPeeking?: boolean;
  railSlide?: "click" | "key" | "fold" | "fade" | "none" | undefined;
  railToggle?: { collapsed: boolean; onToggle: () => void } | undefined;
  railOpen?: boolean;
  centre: JSX.Element;
  shelf: JSX.Element;
  shelfTabs?: JSX.Element;
  shelfPlacement?: ShelfPlacement;
  widths?: Widths;
  overlay: JSX.Element;
  cover?: JSX.Element;
  covered?: boolean;
  onOverlaid?: (overlaid: boolean) => void;
}) => {
  const [shelfFocus, setShelfFocus] = createSignal<Element | null>(null, { ownedWrite: true });

  const sync = () => setShelfFocus(shelfFocusOf(document.activeElement));

  makeEventListener(document, "focusin", sync);
  makeEventListener(document, "focusout", sync);

  const placement = () => props.shelfPlacement ?? SETTLED;

  const railMode = () => railView(props.widths, props.railPeeking);

  let windowElement: HTMLDivElement | undefined;
  let railElement: HTMLElement | undefined;
  let railBody: HTMLDivElement | undefined;
  let shelfSection: HTMLElement | undefined;

  provideFocusTarget("rail.region", () => railElement);
  provideFocusTarget("rail.body", () => railBody);
  provideFocusTarget("rail.first", () => railElement?.querySelector<HTMLElement>(".rail-row"));
  provideFocusTarget("shelf.region", () => shelfSection);

  const [centreElement, setCentreElement] = createSignal<HTMLElement>();
  const [measured, setMeasured] = createSignal<"reserved" | "overlay">("reserved");
  const mode = () => placement().covering ? "overlay" : measured();
  createEffect(createMemo(() => mode() === "overlay"), overlaid => { props.onOverlaid?.(overlaid); });

  const measure = () => {
    if (!windowElement || windowElement.clientWidth === 0) return;
    const style = getComputedStyle(windowElement);
    const available = windowElement.clientWidth - parseFloat(style.getPropertyValue("--rail-width")) - parseFloat(style.getPropertyValue("--shelf-span"));
    setMeasured(available < parseFloat(style.getPropertyValue("--centre-min-width")) ? "overlay" : "reserved");
  };

  onSettled(() => {
    measure();

    if (typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(measure);

    for (const element of [windowElement, windowElement?.querySelector(".rail"), windowElement?.querySelector(".shelf")]) {
      if (element) observer.observe(element);
    }

    return () => observer.disconnect();
  });
  createEffect(() => props.widths?.style(), () => { if (unmountDeferred()) setTimeout(measure); else measure(); });
  const shownNow = createMemo(() => placement().shown);
  const coveringNow = createMemo(() => placement().covering);

  createEffect(() => [shownNow(), coveringNow()], () => {
    const drawer = windowElement?.querySelector('.drawer[data-open="true"]');
    setShelfSliding(untrack(() => !drawer && mode() === "reserved" && placement().animated && placement().rendered && !(placement().folding && !placement().open)));
  }, { defer: true });
  createEffect(() => placement().sliding === false, stopped => { if (stopped) setShelfSliding(false); });
  onCleanup(() => placement().onSettle());
  const shelfElement = () => windowElement?.querySelector<HTMLElement>(".shelf") ?? undefined;
  const maximiseSlide = createMaximiseSlide(shelfElement, () => placement().open && !placement().reducedMotion);

  const maximised = createMemo(() => placement().maximised === true);

  createEffect(() => {
    maximised();

    return maximiseSlide.visibleWidth();
  }, widthBefore => {
    const shelf = shelfElement();
    maximiseSlide.cancel();

    if (!windowElement || !shelf?.animate || untrack(() => mode() !== "reserved" || !placement().animated || !placement().open)) return;
    maximiseSlide.start(widthBefore, untrack(() => placement().keyed === true), () => setShelfSliding(false));
  }, { defer: true });

  const reserved = createMemo<boolean>((prev = false) => placement().sliding === true ? prev && placement().shown : placement().shown);
  createEffect(() => placement().reducedMotion, reduced => { if (reduced) setShelfSliding(false); });
  onCleanup(() => setShelfSliding(false));

  const centreShift = createCentreRide(() => props.widths, () => props.railSlide, centreElement);

  const coveredInert = () => props.covered || undefined;

  const shelfInert = () => !placement().open && !placement().peeking || props.covered;

  bindSurface({ id: "centre", element: centreElement });

  return (
  <div class="window" data-rail={props.railOpen === false ? "closed" : "open"} data-shelf-maximised={String(mode() === "reserved" && placement().maximised === true)} data-layout-root="" ref={(element) => { windowElement = element; props.widths?.attach(element); }} style={props.widths?.style()} data-shelf={shelfStateOf(placement())} data-shelf-peek={String(placement().covering === true)} data-shelf-mode={mode()} data-shelf-shown={String(placement().shown)} data-shelf-reserved={String(reserved())} data-shelf-key={String(placement().keyed === true)} data-shelf-fold={String(placement().folding === true)} data-shelf-animated={String(placement().animated)}>
    <header class="header">{props.header}</header>
    <div {...props.tabs} inert={coveredInert()} style={{ display: "grid", "grid-area": "2 / 1", "min-height": "0", "min-width": "0" }}>
    <div class="columns" style={{ "grid-area": "1 / 1" }}>
      <section class="rail" ref={railElement} aria-busy={props.busy ? "true" : undefined} data-collapsed={railMode().strip ? "true" : undefined} data-peek={railMode().peek ? "true" : undefined} data-slide={props.railSlide} data-layout-panel="rail" aria-label={copy.rail}>
        <Show when={railMode().strip}>
          <Show when={!railMode().peek}><StripHead toggle={props.railToggle} /></Show>
          {props.railStrip}
        </Show>
        <div class="rail-body" ref={railBody} inert={(props.widths?.collapsed() && !props.railPeeking) || undefined} aria-hidden={props.widths?.collapsed() && !props.railPeeking ? "true" : undefined}>
          {props.rail}
        </div>
      </section>
      <section class="centre" ref={setCentreElement} data-rail-slide={props.railSlide} data-rail-shift={centreShift()} aria-busy={props.busy ? "true" : undefined} data-layout-panel="centre" aria-label={copy.centreRegion}>
        {props.centre}
      </section>
      <Show when={props.widths}>{(widths) => <ResizeEdge class="rail-edge" side={widths().rail} onDragging={setResizeDragging} />}</Show>
    </div>
    <Show when={mode() === "overlay" && placement().rendered && !placement().covering}>
      <div class="shelf-scrim" onPointerDown={(event) => event.preventDefault()} onClick={() => placement().onClose?.()} />
    </Show>
    <div class="overlay">{props.overlay}</div>
    <section
      class="shelf"
      data-layout-panel="shelf"
      aria-label={copy.shelfLabel}
      data-open={String(placement().shown)}
      data-animated={String(placement().animated)}
      hidden={!placement().rendered}
      inert={shelfInert()}
      ref={element => { shelfSection = element; untrack(placement).attach?.(element); }}
    >
      {props.shelfTabs}
      <div class="shelf-controls">
        <Show when={mode() === "reserved" && placement().onMaximise}>
          <IconButton aria-label={placement().maximised ? copy.restore : copy.maximise} action={shelfFocus() ? "shelf.maximise" : undefined} onClick={event => placement().onMaximise?.(activationSource(event))}>
            <Show when={placement().maximised} fallback={<Maximize class="icon" aria-hidden="true" />}><Minimize class="icon" aria-hidden="true" /></Show>
          </IconButton>
        </Show>
        <Show when={placement().onClose}>
          <IconButton icon="close" aria-label={copy.closeShelf} action={shelfFocus()?.closest(".shelf-controls") && !triage.on() ? "shelf.close" : undefined} onClick={event => placement().onClose?.(activationSource(event))}><X class="icon" aria-hidden="true" /></IconButton>
        </Show>
      </div>
      {props.shelf}
    </section>
    <Show when={props.widths}>
      {(widths) => (
        <div
          class="shelf-edge-slot"
          data-open={String(placement().shown)}
          data-animated={String(placement().animated)}
          hidden={!placement().rendered || (mode() === "reserved" && placement().maximised === true)}
          inert={!placement().open}
        >
          <ResizeEdge class="shelf-edge" side={widths().shelf} onDragging={setResizeDragging} />
        </div>
      )}
    </Show>
    </div>
    <div class="cover">{props.cover}</div>
  </div>
  );
};
