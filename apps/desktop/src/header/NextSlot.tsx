import { createSignal, For, Show } from "solid-js";
import { IconButton } from "../ui/IconButton";
import { Popover } from "../ui/Popover";
import type { QueueItem } from "../rail/attention";
import { copy } from "./copy";

const weightText = (item: QueueItem) => item.weight === "quick" ? copy.quick : copy.deep;

/** NJ1, NJ2: the Window bar's Next slot: the head of the queue as one button, and a count button that opens the queue's list. Nothing shows while the queue is empty. */
export const NextSlot = (props: { queue: readonly QueueItem[]; onNext: () => void; onPick: (item: QueueItem) => void }) => {
  const [open, setOpen] = createSignal(false);

  return (
    <Show when={props.queue[0]}>
      {(head) => (
        <>
          <IconButton class="next-button" aria-label={copy.nextName} onClick={() => props.onNext()}>
            {copy.next(head().node.name, weightText(head()))}
          </IconButton>
          <Popover.Root open={open()} onOpenChange={({ open: next }) => setOpen(next)}>
            <Popover.Trigger render={(trigger) => <IconButton {...trigger} class="next-count" aria-label={copy.queueCount(props.queue.length)}>{props.queue.length}</IconButton>} />
            <Popover.Content side="bottom" align="end" class="next-list" aria-label={copy.queueName}>
              <For each={props.queue}>
                {(item) => <IconButton class="next-row" aria-label={copy.queueRow(item.project, item.node.name, weightText(item))} onClick={() => { setOpen(false); props.onPick(item); }}>{copy.queueRow(item.project, item.node.name, weightText(item))}</IconButton>}
              </For>
            </Popover.Content>
          </Popover.Root>
        </>
      )}
    </Show>
  );
};
