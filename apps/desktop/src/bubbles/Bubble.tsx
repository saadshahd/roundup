import { makeEventListenerStack } from "@solid-primitives/event-listener";
import { makeResizeObserver } from "@solid-primitives/resize-observer";
import { createMessageToast } from "../ink/messageToast";
import { createEffect, createMemo, For, onCleanup, Show, untrack } from "solid-js";
import { Portal } from "@solidjs/web";
import { provideFocusTarget } from "../keys/focus";
import { registerKeys } from "../keys/registry";
import { createBubbleKeys } from "./bubbleKeys";
import { Find } from "../terminal/Find";
import { Panel } from "../ui/Panel";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { useConnectedProject } from "../state/connectedProject";
import { createFileDrop } from "../terminal/fileDrop";
import { copy } from "./copy";
import type { Screens } from "../terminal/screens";
import { clamped, isFilled, resizedAbout, STEP, toggledFill, ZONES } from "./places";
import type { Place, Extent, Zone } from "./places";

const ESCAPE = "Escape".split(" ");

const EDGE = 8;

const CORNER = 16;

const zoneBox = (place: Place, zone: Zone) => {
  const thick = zone.sx !== 0 && zone.sy !== 0 ? CORNER : EDGE;

  const along = (low: number, size: number, sign: number, span: number): [number, number] =>
    sign < 0 ? [low - span / 2, span] : sign > 0 ? [low + size - span / 2, span] : [low + CORNER / 2, size - CORNER];

  const [left, width] = along(place.x, place.w, zone.sx, thick);
  const [top, height] = along(place.y, place.h, zone.sy, thick);

  return { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` };
};

const SHIFT = "Shift+".split(" ")[0]!;

const ARROWS = new Map<string, [number, number]>(Object.entries({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }));

const BubbleControls = (props: { filled: boolean; minimise: () => void; toggleFill: () => void; close: () => void }) => (
  <span class="bubble-controls">
    <IconButton data-feedback="ink" aria-label={copy.minimise} onClick={props.minimise}><Icon name="minus" /></IconButton>
    <IconButton data-feedback="ink" aria-label={props.filled ? copy.restore : copy.maximise} onClick={props.toggleFill}>
      <Show when={props.filled} fallback={<Icon name="maximize" />}><Icon name="minimize" /></Show>
    </IconButton>
    <IconButton icon="close" data-feedback="ink" aria-label={copy.close} onClick={props.close}><Icon name="x" /></IconButton>
  </span>
);

const offButton = (event: Event, run: () => void) => {
  // SAFETY: a pointer or mouse event on the header always targets an Element.
  if (!(event.target as Element).closest("button")) run();
};

export const Bubble = (props: {
  id: string;
  preparing?: boolean;
  hostRef?: (host: HTMLElement, settled: () => boolean) => void;
  screens: Screens;
  name: string;
  place: Place;
  placed: boolean;
  origin: { left: number; top: number };
  extent(): Extent;
  setPlace(id: string, place: Place): void;
  readOnly(): boolean;
  close(id: string): Promise<void>;
  menu(event: MouseEvent): void;
  toggleMinimised(id: string): void;
}) => {
  const id = () => props.id;
  let body: HTMLDivElement | undefined;
  let frame: number | null = null;

  const place = () => props.place;
  const retry = () => props.screens.retry(id());
  createMessageToast({ started: true, get message() { return props.screens.failure(id()); }, dismiss: () => props.screens.dismiss(id()), get recover() { return retry() ? { run: () => retry()?.() } : undefined; } });
  const dropOver = createFileDrop(useConnectedProject(), () => props.screens, () => props.preparing ? null : id(), () => body);

  const refit = () => {
    frame = null;

    if (body && !props.preparing && !place().min && !props.readOnly()) props.screens.resize(id(), props.screens.emulatorFor(id()).fit(), true);
  };

  const refitNextFrame = () => {
    frame ??= requestAnimationFrame(refit);
  };

  onCleanup(() => {
    if (frame !== null) cancelAnimationFrame(frame);

    props.screens.viewing(id(), false);
    props.screens.hide(id());
  });

  createEffect(() => props.preparing || !props.placed ? null : { id: id(), open: !place().min }, viewing => { if (viewing) untrack(() => props.screens.viewing(viewing.id, viewing.open)); });

  const mount = () => {
    provideFocusTarget(`bubble.${id()}`, () => body?.querySelector<HTMLElement>("textarea, [tabindex]"));
    createEffect(createMemo(() => props.preparing ? null : id()), terminal => untrack(() => { if (terminal !== null && body) props.screens.resize(terminal, props.screens.show(terminal, body, false)); }));

    const watched = typeof ResizeObserver !== "undefined" ? makeResizeObserver(refitNextFrame) : undefined;

    return (host: HTMLDivElement) => {
      body = host;
      props.hostRef?.(host, () => restoreResize === undefined);
      watched?.observe(host);
    };
  };

  createEffect(createMemo(() => place().min), (folded) => { if (!folded) refitNextFrame(); }, { defer: true });

  const [listen, clearListeners] = makeEventListenerStack(window);

  let restoreResize: (() => void) | undefined;

  const keys = createBubbleKeys({ id, screens: () => props.screens, body: () => body, enabled: () => !props.preparing && !props.readOnly(), refit: refitNextFrame });

  registerKeys({ kind: "app" }, [{ chords: ESCAPE, when: () => props.preparing || restoreResize !== undefined, run: () => { if (props.preparing) void props.close(id()); else restoreResize?.(); } }]);
  onCleanup(() => restoreResize?.());

  const drag = (start: PointerEvent, change: (from: Place, dx: number, dy: number) => Place) => {
    if (start.button !== 0 || restoreResize) return;

    start.preventDefault();
    start.stopPropagation();

    const from = place();
    const target = start.currentTarget;
    let pointer = { x: start.clientX, y: start.clientY };
    let pending: number | null = null;
    let settled = false;

    const apply = () => {
      pending = null;
      props.setPlace(id(), change(from, pointer.x - start.clientX, pointer.y - start.clientY));
    };

    const move = (event: PointerEvent) => {
      if (event.pointerId !== undefined && event.pointerId !== start.pointerId) return;
      pointer = { x: event.clientX, y: event.clientY };

      pending ??= requestAnimationFrame(apply);
    };

    const finish = (restore: boolean) => {
      if (settled) return;
      settled = true;
      clearListeners();
      restoreResize = undefined;

      if (pending !== null) cancelAnimationFrame(pending);

      if (restore) props.setPlace(id(), from);
      else if (pending !== null) apply();
      pending = null;

      if (target instanceof Element && target.hasPointerCapture?.(start.pointerId)) target.releasePointerCapture(start.pointerId);
    };

    const cancel = () => finish(true);
    const up = (event: PointerEvent) => { if (event.pointerId === undefined || event.pointerId === start.pointerId) finish(false); };

    const cancelled = (event: PointerEvent) => { if (event.pointerId === undefined || event.pointerId === start.pointerId) cancel(); };

    const focus = (event: FocusEvent) => { if (event.target !== target) cancel(); };

    listen("pointermove", move);
    listen("pointerup", up);
    listen("pointercancel", cancelled);
    listen("blur", event => { if (event.target === event.currentTarget) cancel(); }, { capture: true });
    listen("focusin", focus);
    restoreResize = cancel;

    try {
      if (!settled && target instanceof Element) target.setPointerCapture?.(start.pointerId);
    } catch {}
  };

  const resize = (start: PointerEvent, zone: Zone) => drag(start,
    (from, dx, dy) => resizedAbout(from, zone, dx, dy, props.extent()));

  let header: HTMLElement | undefined;

  registerKeys({ kind: "region", element: () => header }, [{
    chords: [...ARROWS.keys(), ...[...ARROWS.keys()].map((key) => `${SHIFT}${key}`)],
    when: (press) => press.target === header,
    run: (press) => {
      const arrow = ARROWS.get(press.key)!;
      const from = place();

      props.setPlace(id(), clamped(press.shiftKey ? { ...from, w: from.w + arrow[0] * STEP, h: from.h + arrow[1] * STEP } : { ...from, x: from.x + arrow[0] * STEP, y: from.y + arrow[1] * STEP }, props.extent()));
    },
  }]);

  let panel: HTMLElement | undefined;

  createEffect(() => !place().min, open => {
    if (!panel?.showPopover) return;

    if (open && !panel.matches(":popover-open")) panel.showPopover();
    else if (!open && panel.matches(":popover-open")) panel.hidePopover();
  });

  const dismissed = (press: Event): void => {
    const target = press.target;

    if (!(press instanceof PointerEvent) || press.button !== 0 || (target instanceof Element && target.closest(".terminal-tab-pair"))) return;

    if (props.preparing) props.toggleMinimised(id());
    else if (!place().min) props.setPlace(id(), { ...place(), min: true });
  };

  return (
    <Panel.Root open={!place().min} onPointerDownOutside={dismissed}
      persistentElements={[() => document.querySelector(".hint-line")]} >
      <Portal>
        <Panel.Content ref={(element: HTMLElement) => (panel = element)} class="bubble-frame" role="presentation" popover="manual"
          style={{ display: place().min ? "none" : "block", left: `${props.origin.left}px`, top: `${props.origin.top}px` }}>
          <section class="bubble" data-bubble={id()} role="group" aria-label={props.name || copy.newTerminal} hidden={place().min}
            style={{ left: `${place().x}px`, top: `${place().y}px`, width: `${place().w}px`, height: `${place().h}px` }}>
            <header class="bubble-header" tabindex="0" ref={header} onContextMenu={(event) => props.menu(event)} onPointerDown={(event) => offButton(event, () => drag(event, (from, dx, dy) => clamped({ ...from, x: from.x + dx, y: from.y + dy }, props.extent())))}
              onDblClick={(event) => offButton(event, () => props.setPlace(id(), toggledFill(place(), props.extent())))}>
              <span class="bubble-name">{props.name}</span>
              <BubbleControls filled={isFilled(place(), props.extent())} minimise={() => props.toggleMinimised(id())}
                toggleFill={() => props.setPlace(id(), toggledFill(place(), props.extent()))} close={() => void props.close(id())} />
            </header>
            <Show when={keys.finding()}><Find query={keys.query()} setQuery={keys.setQuery} find={keys.find} close={keys.close} /></Show>
            <div class={["bubble-body", { "drop-over": dropOver() }]} data-bubble-open={!place().min ? "true" : undefined} tabindex="-1" ref={mount()} />
          </section>
          <For each={ZONES}>{(zone) => (
            <span class="bubble-zone" data-zone={zone.name} data-zone-of={id()} aria-hidden="true" hidden={place().min}
              style={{ cursor: zone.cursor, ...zoneBox(place(), zone) }} onPointerDown={(event) => resize(event, zone)} />
          )}</For>
        </Panel.Content>
      </Portal>
    </Panel.Root>
  );
};

