import { For, Show } from "solid-js";
import type { SettleClear } from "@contracts/pad/SettleClear";
import { BusyButton } from "../ui/BusyButton";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { createPadCleared } from "./padCleared";
import { usePadList } from "./padList";

const clearedText = (clear: SettleClear, workstream: (id: string) => string) => clear.workstream === null ? `${copy.expiredLead} ${copy.expiredCount(clear.pads.length)}.` : copy.clearedLine(clear.pads.length, workstream(clear.workstream), clear.kept);

export const PadClearedLines = () => {
  const connected = useConnectedProject();
  const cleared = createPadCleared(connected, usePadList());
  const workstream = (id: string) => connected.rail.nodes.find(node => node.id === id)?.name ?? connected.project.name;

  return (
    <For each={cleared.lines()} keyed={clear => `${clear.workstream ?? ""}:${clear.at}`}>{clear => (
      <p class="pads-cleared" data-pads-cleared={clear().workstream ?? "expired"}>
        <span class="pads-cleared-text">
          <span>{clearedText(clear(), workstream)}</span>
          <Show when={cleared.unrestored(clear()) > 0}><span>{copy.notRestored(cleared.unrestored(clear()))}</span></Show>
        </span>
        <BusyButton kind="quiet" busyLabel={copy.undoing} onClick={() => cleared.undo(clear())}>{copy.undo}</BusyButton>
      </p>
    )}</For>
  );
};
