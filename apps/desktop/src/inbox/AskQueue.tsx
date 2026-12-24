import { For, Show } from "solid-js";
import { Menu } from "../ui/Menu";
import { KindGlyph } from "../ink/KindGlyph";
import { copy } from "./copy";
import { railAge } from "../shelf/Age";
import { queueOf, type QueueEntry, type QueueProject } from "./waitingAsks";

export const AskQueue = (props: { projects?: readonly QueueProject[]; entries?: readonly QueueEntry[]; now: () => number; count?: string; onOpen: (entry: QueueEntry) => void }) => {
  const entries = () => props.entries ?? queueOf(props.projects ?? []);
  const lead = () => entries()[0]?.status.kind ?? "needs-you";

  const open = (key: string) => {
    const entry = entries().find(each => each.key === key);

    if (entry) props.onOpen(entry);
  };

  return <Show when={entries().length > 0}>
    <Menu.Root onAction={open}>
      <Menu.Trigger data-button="quiet" class="ask-queue-count" aria-label={copy.askQueueCount(entries().length)}>
        <Show when={props.count === undefined || entries().length === 1}><KindGlyph kind={lead()} decorative /></Show>
        <span class="ask-queue-number" aria-hidden="true">{props.count ?? entries().length}</span>
      </Menu.Trigger>
      <Menu.Content aria-label={copy.askQueue} class="ask-queue">
        <For each={entries()} keyed={entry => entry.key}>{entry => <Menu.Item value={entry().key} class="ask-queue-row">
          <KindGlyph kind={entry().status.kind} />
          <span class="ask-queue-ask">{entry().ask}</span>
          <span class="ask-queue-meta">
            <span class="ask-queue-agent">{entry().agent}</span>
            <span class="ask-queue-project">{entry().project}</span>
            <span class="ask-queue-wait">{copy.weightWait(entry().weight === "quick" ? copy.quick : copy.deep, railAge(entry().status.since, props.now()))}</span>
          </span>
        </Menu.Item>}</For>
      </Menu.Content>
    </Menu.Root>
  </Show>;
};
