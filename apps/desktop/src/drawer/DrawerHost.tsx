import { isFocusFromKeyboard } from "@ui-sdk/core";
import { bindSurface } from "../state/surfaceStack";
import { surfaceOpen } from "../ui/openSurfaces";
import { CHORDS } from "../keys/chords";
import Maximize from "@lucide/solid/icons/maximize";
import Minimize from "@lucide/solid/icons/minimize";
import { createShelfFrame } from "../shelf/frame";
import { captureFocus, focusCentre } from "../keys/focus";
import { activationSource } from "../keys/registry";
import { registerKeys } from "../keys/registry";
import { keepsEscape } from "../keys/stranded";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import { ConnectedProjectContext } from "../state/connectedProject";
import { useContext, createContext, createEffect, createMemo, createSignal, onCleanup, Show, untrack, type Accessor } from "solid-js";
import { Portal } from "@solidjs/web";
import { Icon } from "../ink/Icon";
import { DRAWER_EASING, fillsCentre } from "./drawer";
import { createWindowAttribute } from "../ui/windowAttribute";
import { createMaximiseSlide, createSlideLifetime } from "../ui/slideLifetime";
import { setDrawerSliding } from "./sliding";
import type { ActivationSource } from "../keys/registry";
import type { DrawerContent, DrawerState } from "./drawer";

export const DrawerMaximisedContext = createContext<Accessor<boolean>>(() => false);

export const DrawerExpandContext = createContext<((host: HTMLElement | undefined) => void) | null>(null);

const focusCloseWhenPainted = (host: HTMLElement | undefined, isOpen: () => boolean) => {
  let pending = true;
  let watch: MutationObserver | undefined;
  const permission = captureFocus();
  const filled = () => [...(host?.children ?? [])].some(child => !child.matches(".drawer-controls"));

  const afterFrame = (run: () => void) => requestAnimationFrame(() => setTimeout(run));

  const take = () => {
    pending = false;

    if (typeof document !== "undefined" && isOpen() && !host?.contains(document.activeElement)) permission(() => host?.querySelector<HTMLElement>(".close")?.focus({ preventScroll: true }));
  };

  afterFrame(() => {
    if (!host || filled() || !isOpen()) return take();

    watch = new MutationObserver(() => {
      if (!filled()) return;

      watch?.disconnect();
      afterFrame(take);
    });
    watch.observe(host, { childList: true });
  });

  return { stayed: (current: HTMLElement | undefined) => pending || (current?.contains(document.activeElement) ?? false), release: () => watch?.disconnect() };
};

const idle = { stayed: (host: HTMLElement | undefined) => host?.contains(document.activeElement) ?? false, release: () => {} };

const namesOf = (states: Record<string, boolean>): string => Object.keys(states).filter(name => states[name]).join(" ");

export const DrawerHost = (props: { drawer: DrawerState; reducedMotion: Accessor<boolean> }) => {
  const connected = useContext(ConnectedProjectContext);
  let openingSelection: string | null | undefined;
  const [mounted, setMounted] = createSignal<DrawerContent | null>(null);
  const [panel, setPanel] = createSignal<HTMLElement>();
  const frame = createShelfFrame(() => props.drawer.surface()?.project ?? null, () => props.reducedMotion(), undefined, undefined, () => props.drawer.surface()?.kind ?? "drawer", fillsCentre);
  const mainArea = createMemo(() => fillsCentre(props.drawer.surface()?.kind));
  const shownMaximised = createMemo(() => mainArea() || frame.maximised());
  const maximiseSlide = createMaximiseSlide(panel, () => props.drawer.content() !== null && !props.reducedMotion() && !mainArea());

  const toggleMaximise = (source: ActivationSource) => {
    if (mainArea()) return;

    const before = maximiseSlide.visibleWidth();
    maximiseSlide.cancel();
    frame.toggleMaximise(source);
    maximiseSlide.start(before, source === "key");
  };

  const size = () => ({ maximised: shownMaximised(), toggle: toggleMaximise });

  createWindowAttribute("data-main-area", panel, () => mainArea() && props.drawer.content() !== null ? "true" : null);

  createEffect(() => props.drawer, drawer => drawer.bindSize(size));

  const [expandHost, setExpandHost] = createSignal<HTMLElement | undefined>(undefined, { ownedWrite: true });

  const expand = () => (
    <Show when={!mainArea()}><IconButton action="shelf.maximise" aria-label={frame.maximised() ? copy.restore : copy.maximise} onClick={event => toggleMaximise(activationSource(event))}>
      <Show when={frame.maximised()} fallback={<Maximize class="icon" aria-hidden="true" />}><Minimize class="icon" aria-hidden="true" /></Show>
    </IconButton></Show>
  );

  const [edgeHovered, setEdgeHovered] = createSignal(false);
  const isOpen = createMemo(() => props.drawer.content() !== null); bindSurface({ id: "drawer", element: panel, open: isOpen });
  const instant = () => props.reducedMotion() || mainArea();
  const [settling, setSettling] = createSignal(false);
  let settleFrame: number | undefined;
  let revision = 0;
  let savedFocus: HTMLElement | null = null;
  let savedRegion: HTMLElement | null = null;
  let openFocus = idle;

  createEffect(isOpen, (open, wasOpen) => {
    const host = untrack(panel);

    if (open && !wasOpen) {
      openingSelection = untrack(() => connected?.rail.selected());
      savedFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      savedRegion = savedFocus?.closest<HTMLElement>("[data-history-region]") ?? null;
      openFocus = focusCloseWhenPainted(host, isOpen);
    } else if (wasOpen && !open) {
      const stayedInDrawer = openFocus.stayed(host);
      openFocus.release();
      openFocus = idle;
      const firstRow = savedRegion?.querySelector<HTMLElement>('.todo-row-button, .pad-name, [data-id][role="treeitem"]');
      const toRefocus = savedFocus?.isConnected ? savedFocus : firstRow ?? savedRegion;

      const regionDestination = toRefocus === savedRegion;
      savedFocus = null;
      savedRegion = null;

      if (stayedInDrawer && untrack(() => connected?.rail.selected()) === openingSelection) captureFocus()(() => {
        if (focusCentre() || !toRefocus?.isConnected) return;

        if (regionDestination && !toRefocus.hasAttribute("tabindex")) toRefocus.tabIndex = -1;
        toRefocus.focus({ preventScroll: true });
      });
    }
  });

  createEffect(() => connected?.rail.selected(), (id, previous) => {
    if (id != null && id !== previous) props.drawer.close(isFocusFromKeyboard() ? "key" : "pointer");
  }, { defer: true });

  const lifetime = createSlideLifetime(() => [panel()]);

  createEffect(() => lifetime.sliding(), sliding => { setDrawerSliding(sliding); });
  onCleanup(() => setDrawerSliding(false));
  createEffect(lifetime.exiting, (exiting, was) => { if (was && !exiting && !untrack(isOpen)) setMounted(null); });

  createEffect(
    () => [props.drawer.content(), props.drawer.source(), instant()] as const,
    ([content, source, reduced], previous) => {
      const current = ++revision;
      cancelAnimationFrame(settleFrame ?? 0);
      setSettling(previous !== undefined && reduced);

      if (content !== null) setMounted(() => content);
      else if (reduced) setMounted(null);

      if (previous === undefined) return;

      const preferenceOnly = previous[0] === content && previous[1] === source;

      lifetime.retarget(content !== null, !reduced && !preferenceOnly);

      if (!reduced) return;

      queueMicrotask(() => {
        if (current !== revision || !panel()?.isConnected) return;
        void panel()!.offsetWidth;
        settleFrame = requestAnimationFrame(() => setSettling(false));
      });
    },
  );

  const reserve = createMemo<boolean>(prev => mainArea() ? false : lifetime.sliding() ? (prev ?? untrack(isOpen)) : isOpen());

  onCleanup(() => { revision++; cancelAnimationFrame(settleFrame ?? 0); });

  createWindowAttribute("data-drawer", panel, () => namesOf({ open: isOpen(), maximised: shownMaximised(), fill: mainArea(), mounted: mounted() !== null, reserve: reserve(), settling: settling() }));

  const canMaximise = (focus: Element | null) => isOpen() && !mainArea() && !!focus && !!panel()?.contains(focus) && !focus.closest('input, textarea, select, [contenteditable], .xterm, .pane-screen, [role=dialog], [role=menu]');

  registerKeys({ kind: "layer", element: panel, active: isOpen, modal: false }, [{
    chords: ["Escape"],
    when: (press) => !surfaceOpen() && !keepsEscape(press.target),
    run: () => { captureFocus(true); props.drawer.close("key"); },
  }, {
    action: CHORDS["shelf.maximise"],
    when: press => canMaximise(press.target instanceof Element ? press.target : null),
    capture: focus => ({
      available: () => canMaximise(focus),
      invoke: () => toggleMaximise("key"),
    }),
  }]);

  return (
    <aside
      class="drawer"
      aria-label={copy.drawer}
      inert={!isOpen()}
      data-open={String(isOpen())}
      data-maximised={String(shownMaximised())}
      data-fill={String(mainArea())}
      data-mounted={String(mounted() !== null)}
      data-reserve={String(reserve())}
      data-motion={instant() ? "none" : "slide"}
      data-settling={String(settling())}
      ref={setPanel}
      onPointerMove={(event) => {
        const host = event.currentTarget;
        const x = event.clientX - host.getBoundingClientRect().left;
        setEdgeHovered(event.target === host && x >= 0 && x < parseFloat(getComputedStyle(host).borderLeftWidth));
      }}
      onPointerLeave={() => setEdgeHovered(false)}
      onPointerDown={(event) => {
        const host = event.currentTarget;
        const x = event.clientX - host.getBoundingClientRect().left;

        if (event.button !== 0 || event.target !== host || x < 0 || x >= parseFloat(getComputedStyle(host).borderLeftWidth)) return;

        event.preventDefault();
        props.drawer.close("pointer");
      }}
      style={{
        cursor: edgeHovered() ? "pointer" : undefined,
        position: "absolute",
        top: "0",
        right: "var(--drawer-right)",
        bottom: "var(--drawer-bottom)",
        transform: isOpen() ? "translateX(0)" : "translateX(calc(100% + var(--drawer-right)))",
        transition: instant() ? "none" : `transform ${props.drawer.source() === "key" ? "var(--duration-key)" : "var(--duration-drawer)"} ${DRAWER_EASING}`,
      }}

    >
      <div class="drawer-controls">
        <Show when={expandHost()} fallback={expand()}>{target => <Portal mount={target()}><div class="pad-toolbar-expand">{expand()}</div></Portal>}</Show>
        <IconButton icon="close" class="close" aria-label={copy.close} onClick={(event) => props.drawer.close(activationSource(event))}>
          <Icon name="x" />
        </IconButton>
      </div>
      <Show when={mounted()} keyed>
        {(content) => <DrawerMaximisedContext value={shownMaximised}><DrawerExpandContext value={setExpandHost}>{content()}</DrawerExpandContext></DrawerMaximisedContext>}
      </Show>
    </aside>
  );
};
