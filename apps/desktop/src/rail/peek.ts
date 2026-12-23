import { createEffect, createSignal, type Accessor } from "solid-js";
import { CHORDS } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import { layerOpen } from "../keys/focus";
import { createEdgePeek } from "../ui/edgePeek";

const STRIP = ".rail-strip";

const HANDLE = ".rail-toggle";

export const createRailPeek = (collapsed: Accessor<boolean>, region: () => Element | null) => {
  const [open, setOpen] = createSignal(false);
  const peeking = () => collapsed() && open();
  const unpeek = () => setOpen(false);
  const peek = () => { if (collapsed()) setOpen(true); };

  createEdgePeek({ edge: "leading", region, sensor: () => region()?.querySelector(STRIP) ?? null, handle: HANDLE, state: { peeking, peek, unpeek } });

  registerKeys({ kind: "app" }, [{ action: CHORDS["rail.close-peek"], searchable: false,
    when: press => !press.defaultPrevented && press.key === "Escape" && peeking() && !layerOpen(true),
    capture: () => ({ available: peeking, invoke: unpeek }) }]);

  createEffect(collapsed, now => { if (!now) unpeek(); });

  return peeking;
};
