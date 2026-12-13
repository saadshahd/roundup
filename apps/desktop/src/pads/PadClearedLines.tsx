import { For, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { createPadCleared } from "./padCleared";
import { usePadList } from "./padList";

export const PadClearedLines = () => {
  const connected = useConnectedProject();
  const cleared = createPadCleared(connected, usePadList());
  const workstream = (id: string) => connected.rail.nodes.find(node => node.id === id)?.name ?? connected.project.name;

  return (
    <For each={cleared.lines()} keyed={clear => `${clear.workstream ?? ""}:${clear.at}`}>{clear => (
      <p class="pads-cleared" data-pads-cleared={clear().workstream ?? "expired"}>
        <span class="pads-cleared-text">
          <span>{clear().workstream === null ? copy.expiredLine(clear().pads.length) : copy.clearedLine(clear().pads.length, workstream(clear().workstream!), clear().kept)}</span>
          <Show when={cleared.unrestored(clear()) > 0}><span>{copy.notRestored(cleared.unrestored(clear()))}</span></Show>
        </span>
        <BusyButton kind="quiet" busyLabel={copy.undoing} onClick={() => cleared.undo(clear())}>{copy.undo}</BusyButton>
      </p>
    )}</For>
  );
};
