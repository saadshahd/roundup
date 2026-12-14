import { createSignal, For, Show } from "solid-js";
import { Popover } from "../ui/Popover";
import { KindGlyph } from "../ink/KindGlyph";
import { copy } from "./copy";
import { queueOf, waited, type QueueEntry, type QueueProject } from "./askQueue";

export const AskQueue = (props: { projects: readonly QueueProject[]; now: () => number; onOpen: (entry: QueueEntry) => void }) => {
  const entries = () => queueOf(props.projects);
  const [open, setOpen] = createSignal(false);

  return <Show when={entries().length > 0}>
    <Popover.Root open={open()} onOpenChange={details => setOpen(details.open)} positioning={{ placement: "bottom-end" }}>
      <Popover.Trigger data-button="quiet" class="ask-queue-count">{copy.askQueueCount(entries().length)}</Popover.Trigger>
      <Popover.Content aria-label={copy.askQueue} class="ask-queue">
        <ul class="inbox-list">
          <For each={entries()} keyed={entry => entry.key}>{entry => <li class="inbox-item" data-row={entry().key}>
            <button type="button" data-button="quiet" class="inbox-row ask-queue-row" onClick={() => { setOpen(false); props.onOpen(entry()); }}>
              <KindGlyph kind={entry().status.kind} />
              <span class="ask-queue-ask">{entry().ask}</span>
              <span class="ask-queue-agent">{entry().agent}</span>
              <span class="ask-queue-project">{entry().project}</span>
              <span class="ask-queue-wait">{waited(entry().status.since, props.now())}</span>
            </button>
          </li>}</For>
        </ul>
      </Popover.Content>
    </Popover.Root>
  </Show>;
};
