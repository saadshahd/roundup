import { createMemo, createSignal, onCleanup, untrack, type Accessor } from "solid-js";
import type { SettleClear } from "@contracts/pad/SettleClear";
import type { PadList } from "./padList";
import type { ConnectedProject } from "../state/connectedProject";

const stamp = (clear: SettleClear) => `${clear.workstream}:${clear.at}`;

const SEVEN_DAYS = 7 * 86_400_000;

/** PA11: the latest settle clear of each Workstream with Pads still to restore, and the one Undo for it. */
export const createPadCleared = (connected: ConnectedProject, list: PadList) => {
  const [clears, setClears] = createSignal<readonly SettleClear[]>([]);
  const [unrestored, setUnrestored] = createSignal<Record<string, number>>({});

  const read = async () => {
    try {
      setClears(await connected.app.rpc("pad.cleared", null));
    } catch {
      // The line is an offer; a failed read leaves the last one in place.
    }
  };

  void read();
  onCleanup(connected.events.subscribe((event) => { if (event.name === "pad.deleted") void read(); }));

  const lines: Accessor<readonly SettleClear[]> = createMemo(() => clears().filter(clear =>
    clear.pads.length > 0 && clear.pads.some(pad => !pad.restored) && connected.now() - clear.at < SEVEN_DAYS));

  const undo = async (clear: SettleClear) => {
    let failed = 0;

    for (const pad of clear.pads.filter(pad => !pad.restored)) {
      try {
        await connected.app.rpc("pad.restore", { project: clear.project, operation: pad.operation });
      } catch {
        failed += 1;
      }
    }

    setUnrestored(counts => ({ ...counts, [stamp(clear)]: failed }));
    await Promise.all([read(), untrack(list.reload)]);
  };

  return { lines, undo, unrestored: (clear: SettleClear) => unrestored()[stamp(clear)] ?? 0 };
};
