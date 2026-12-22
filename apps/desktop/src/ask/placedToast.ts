import type { AskEntry } from "../state/asks";
import type { useConnectedProject } from "../state/connectedProject";
import { ToastQueueContext, type MessageQueue } from "../ink/messageToast";
import { focusPane } from "../bubbles/focus";
import { flush, onCleanup, useContext } from "solid-js";
import { copy } from "./copy";
import { openPart } from "./AskRows";

const placedAt = (connected: ReturnType<typeof useConnectedProject>, dest: ReturnType<ReturnType<typeof useConnectedProject>["asks"]["destination"]>, part: AskEntry["parts"][number]) => {
  const id = part.placement.kind === "routed" ? part.placement.workstream : part.placement.kind === "new" ? part.placement.workstream : undefined;
  const nodes = dest && !dest.local ? dest.nodes() : connected.rail.nodes;

  return { id, name: nodes.find(node => node.id === id)?.name ?? (part.placement.kind === "new" ? part.placement.title : "") };
};

const showPlaced = (connected: ReturnType<typeof useConnectedProject>, queue: MessageQueue | null, { entry, index }: { entry: AskEntry; index: number }, bar: { close: (restore: boolean) => void; open: () => void }): void => {
  const part = entry.parts[index];

  if (!part) return;

  const item = ["ask-placed", entry.key, index].join(":");
  const dest = connected.asks.destination(entry, index);
  const project = dest?.project.name ?? connected.project.name;

  bar.close(true);

  if (part.placement.kind === "unclear") {
    queue?.notify?.({ key: item, item, kind: "needs-you", name: copy.askWaiting, line: part.text, selected: false, open: () => {
      bar.open();

      return null;
    } });

    return;
  }

  const { id, name } = placedAt(connected, dest, part);

  queue?.notify?.({ key: item, item, kind: "done", name: copy.askPlaced(project, name), line: part.text, selected: false, open: () => {
    if (id !== undefined) openPart(connected, entry, index, id, () => bar.close(false));

    return null;
  } });
};

export const watchPlaced = (connected: ReturnType<typeof useConnectedProject>, bar: { close: (restore: boolean) => void; open: () => void }): void => {
  const queue = useContext(ToastQueueContext);

  onCleanup(connected.asks.placed(end => showPlaced(connected, queue, end, bar)));
};

export const closeOntoDoor = (connected: ReturnType<typeof useConnectedProject>, id: string, close: () => void): void => {
  close();
  connected.rail.select(id);
  flush();
  focusPane();
};
