import { bindSurface } from "../state/surfaceStack";
import { createEffect, createMemo, createSignal, onCleanup, Show } from "solid-js";
import type { PadNeed } from "@contracts/pad/PadNeed";
import { focusCentre, captureFocus } from "../keys/focus";
import { registerKeys } from "../keys/registry";
import { keepsEscape } from "../keys/stranded";
import { surfaceOpen } from "../ui/openSurfaces";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { DrawerMaximisedContext } from "../drawer/DrawerHost";
import { PadDrawer } from "./PadDrawer";
import { usePadList } from "./padList";
import type { PadCentreOpen } from "../drawer/padCentreState";
import { createPull } from "../ui/pull";
import { createWindowAttribute } from "../ui/windowAttribute";
import { Icon } from "../ink/Icon";
import { Tip } from "../ui/Tip";
import "./centre.css";

const needChip = (need: PadNeed | undefined) => need ? need.kind === "pick" ? copy.needPick : copy.needRead : copy.needDone;

const NeedBar = (props: { name: string }) => {
  const list = usePadList();
  const need = createMemo(() => list.pads().find(pad => pad.name === props.name)?.need);
  const [last, setLast] = createSignal<PadNeed["kind"] | null>(null);

  createEffect(need, current => { if (current) setLast(current.kind); });

  return (
    <Show when={need() ?? last()}>
      <div class="pad-need" data-pad-need-bar data-done={String(!need())}>
        <span class="pad-need-chip" data-need-chip={need()?.kind ?? "done"}>{needChip(need())}</span>
        <span class="pad-need-why">{need()?.why ?? copy.needAnswered}</span>
      </div>
    </Show>
  );
};

const PadCentreBody = (props: { open: PadCentreOpen; host: () => HTMLElement | undefined; frame: () => HTMLElement | undefined; shut: () => void }) => {
  const connected = useConnectedProject();
  const list = usePadList();
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  const region = opener?.closest<HTMLElement>("[data-history-region]") ?? null;
  const leave = () => { connected.padCentre.close(); props.shut(); };

  registerKeys({ kind: "layer", element: () => props.frame(), active: () => true, modal: false }, [{
    chords: ["Escape"],
    when: press => !surfaceOpen() && !keepsEscape(press.target),
    run: () => { captureFocus(true); props.shut(); connected.padCentre.shutDown(); },
  }]);

  onCleanup(() => {
    const active = document.activeElement;
    const stayed = !active || active === document.body || props.frame()?.contains(active);

    if (!stayed) return;

    captureFocus()(() => {
      const target = opener?.isConnected ? opener : region?.querySelector<HTMLElement>('.todo-row-button, .pad-name, [data-id][role="treeitem"]') ?? region;

      if (focusCentre() || !target?.isConnected) return;

      if (target === region && !target.hasAttribute("tabindex")) target.tabIndex = -1;
      target.focus({ preventScroll: true });

      if (document.activeElement === target) return;

      queueMicrotask(() => { if (document.activeElement === document.body && target.isConnected) target.focus({ preventScroll: true }); });
    });
  });

  return (
    <DrawerMaximisedContext value={() => true}>
    <PadDrawer
      name={props.open.name}
      heading={props.open.heading}
      pads={list.pads}
      onLateFailure={props.open.onLateFailure ?? (() => {})}
      onFailureCleared={props.open.onFailureCleared}
      below={<NeedBar name={props.open.name} />}
      surface={{ close: leave, reopen: name => connected.padCentre.open(name, { heading: undefined }) }}
    />
    </DrawerMaximisedContext>
  );
};

export const PadCentre = () => {
  const connected = useConnectedProject();
  const open = () => connected.padCentre.current();
  const pad = () => open() ?? connected.padCentre.shut();
  const [host, setHost] = createSignal<HTMLElement>();
  const [frame, setFrame] = createSignal<HTMLElement>();
  const [spine, setSpine] = createSignal<HTMLElement>();
  const padList = usePadList();
  const need = () => padList.pads().find(row => row.name === pad()?.name)?.need;
  const extent = () => Math.max(0, (frame()?.clientWidth ?? 0) - (spine()?.offsetWidth ?? 0));

  const pull = createPull({
    extent,
    shut: () => open() === null,
    reduced: connected.reducedMotion,
    now: () => performance.now(),
    begin: () => {
      const shut = connected.padCentre.shut();

      if (shut) connected.padCentre.open(shut.name, { heading: undefined });
    },
    settle: shut => { if (shut) connected.padCentre.shutDown(); },
  });

  const fraction = () => {
    const position = pull.position();

    if (position === null) return open() === null ? 1 : 0;

    return extent() > 0 ? position / extent() : 0;
  };

  bindSurface({ id: "pad", element: frame, open: () => open() !== null });

  createWindowAttribute("data-main-area", host, () => open() !== null && fraction() === 0 ? "true" : null);
  createWindowAttribute("data-pad-centre", host, () => open() === null ? null : fraction() > 0 ? "moving" : "settled");

  createEffect(() => connected.rail.selected(), (id, previous) => {
    if (id != null && id !== previous) { pull.reset(); connected.padCentre.close(); }
  }, { defer: true });

  return (
    <div class="pad-frame" ref={setFrame} data-shown={String(pad() !== null)} data-open={String(open() !== null)} style={{ "--pull": fraction() }}>
      <section class="pad-centre" ref={setHost} aria-label={open()?.name ?? ""} data-open={String(open() !== null)} data-moving={String(fraction() > 0)} inert={open() === null}>
        <Show when={open()} keyed>{current => <PadCentreBody open={current} host={host} frame={frame} shut={pull.reset} />}</Show>
      </section>
      <Show when={pad() !== null}>
        <Tip kind="changing" text={pad()?.name ?? ""}>{trigger => (
          <button {...trigger({ ref: setSpine, onPointerDown: pull.down, onPointerMove: pull.move, onPointerUp: pull.up, onPointerCancel: pull.up, onClick: event => pull.press(extent(), event.detail === 0) })}
            type="button" class="pad-spine" aria-label={pad()?.name} aria-expanded={open() !== null ? "true" : "false"}>
            <Icon name="right" />
            <span class="pad-spine-mark"><Icon name="sticky-note" /><Show when={need()}><span class="pad-spine-need" data-pad-spine-need aria-hidden="true" /></Show></span>
          </button>
        )}</Tip>
      </Show>
    </div>
  );
};
