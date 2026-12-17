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

const PadCentreBody = (props: { open: PadCentreOpen; host: () => HTMLElement | undefined }) => {
  const connected = useConnectedProject();
  const list = usePadList();
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  const region = opener?.closest<HTMLElement>("[data-history-region]") ?? null;
  const leave = () => connected.padCentre.close();

  registerKeys({ kind: "layer", element: () => props.host(), active: () => true, modal: false }, [{
    chords: ["Escape"],
    when: press => !surfaceOpen() && !keepsEscape(press.target),
    run: () => { captureFocus(true); leave(); },
  }]);

  onCleanup(() => {
    const active = document.activeElement;
    const stayed = !active || active === document.body || props.host()?.contains(active);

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
      above={
        <button type="button" class="pad-back" onClick={leave}>
          {props.open.door === null ? copy.back : copy.backTo(props.open.door)}
        </button>
      }
      below={<NeedBar name={props.open.name} />}
      surface={{ close: leave, reopen: name => connected.padCentre.open(name, { heading: undefined }) }}
    />
    </DrawerMaximisedContext>
  );
};

export const PadCentre = () => {
  const connected = useConnectedProject();
  const open = () => connected.padCentre.current();
  const [host, setHost] = createSignal<HTMLElement>();

  bindSurface({ id: "pad", element: host, open: () => open() !== null });

  createEffect(() => [host(), open() !== null] as const, ([element, shown]) => {
    const window = element?.closest<HTMLElement>(".window");

    if (shown) window?.setAttribute("data-main-area", "true");

    return () => window?.removeAttribute("data-main-area");
  });

  createEffect(() => connected.rail.selected(), (id, previous) => {
    if (id != null && id !== previous) connected.padCentre.close();
  }, { defer: true });

  return (
    <section class="pad-centre" ref={setHost} aria-label={open()?.name ?? ""} data-open={String(open() !== null)} inert={open() === null}>
      <Show when={open()} keyed>{current => <PadCentreBody open={current} host={host} />}</Show>
    </section>
  );
};
