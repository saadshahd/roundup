import { Show } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { AskQueue } from "../inbox/AskQueue";
import { queueEntryOf } from "../inbox/waitingAsks";
import type { AttentionQueueItem, QueueItem } from "../rail/attention";
import { copy } from "./copy";

export const NextSlot = (props: {
  queue: readonly QueueItem[];
  entries?: readonly AttentionQueueItem[];
  now?: () => number;
  onNext: () => void;
  onPick?: (item: QueueItem) => void;
  onTerminal?: (path: string, terminal: TerminalInfo) => void;
}) => {
  const list = () => (props.entries ?? props.queue).map(queueEntryOf);

  return (
    <>
      <Show when={props.queue[0]}>
        {(head) => (
          <button
            type="button"
            data-button="quiet"
            class="next-button"
            onClick={() => props.onNext()}
          >
            {copy.next(
              head().node.name,
              head().weight === "quick" ? copy.quick : copy.deep,
            )}
          </button>
        )}
      </Show>
      <AskQueue
        entries={list()}
        now={props.now ?? Date.now}
        onOpen={(entry) => {
          if (entry.id !== null) {
            const picked = props.queue.find(
              (item) => item.path === entry.path && item.node.id === entry.id,
            );

            if (picked) props.onPick?.(picked);
          } else if (entry.terminal) props.onTerminal?.(entry.path, entry.terminal);
        }}
      />
    </>
  );
};
