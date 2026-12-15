import { Show } from "solid-js";
import { IconButton } from "../ui/IconButton";
import type { QueueItem } from "../rail/attention";
import { copy } from "./copy";

/** NJ1, NJ2: the Window bar's Next slot: the head of the queue as one button. Nothing shows while the queue is empty. The count and the list beside it are the ask queue's (OAP7). */
export const NextSlot = (props: {
  queue: readonly QueueItem[];
  onNext: () => void;
}) => (
  <Show when={props.queue[0]}>
    {(head) => (
      <IconButton
        class="next-button"
        aria-label={copy.nextName}
        onClick={() => props.onNext()}
      >
        {copy.next(
          head().node.name,
          head().weight === "quick" ? copy.quick : copy.deep,
        )}
      </IconButton>
    )}
  </Show>
);
