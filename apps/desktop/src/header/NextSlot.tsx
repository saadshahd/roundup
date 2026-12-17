import { Show } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { AskQueue } from "../inbox/AskQueue";
import { queueEntryOf } from "../inbox/waitingAsks";
import type { AttentionQueueItem, QueueItem } from "../rail/attention";
import { snoozable } from "../rail/snooze";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";

/** NQB1: what the one-move buttons do to an ask. `done` is `undefined` when its Project is gone. */
export type AskMoves = {
  onDismiss: (item: QueueItem) => void;
  done: (
    item: QueueItem,
  ) => { offered: () => boolean; run: () => void } | undefined;
  onSnooze: (item: QueueItem) => void;
};

const inert = (on: boolean) => (on ? undefined : "true");

/** NQB1: dismiss, mark done or snooze one ask; every slot is laid out for every ask, so the row never shifts. */
const AskActions = (props: AskMoves & { item: QueueItem }) => {
  const done = () => props.done(props.item);

  return (
    <span class="ask-actions">
      <IconButton
        aria-label={copy.dismissAsk}
        tooltip={copy.dismissAsk}
        onClick={() => props.onDismiss(props.item)}
      >
        <Icon name="x" />
      </IconButton>
      <IconButton
        aria-label={copy.markDone}
        tooltip={copy.markDone}
        aria-disabled={inert(done()?.offered() === true)}
        onClick={() => done()?.run()}
      >
        <Icon name="check" />
      </IconButton>
      <IconButton
        aria-label={copy.snoozeThreeHours}
        tooltip={copy.snoozeThreeHours}
        aria-disabled={inert(snoozable(props.item.node))}
        onClick={() => props.onSnooze(props.item)}
      >
        <Icon name="clock" />
      </IconButton>
    </span>
  );
};

export const NextSlot = (
  props: {
    queue: readonly QueueItem[];
    entries?: readonly AttentionQueueItem[];
    /** NQB2: the queued Agent now selected, if any; the slot shows it, else the head. */
    current?: QueueItem | null;
    now?: () => number;
    onPick: (item: QueueItem) => void;
    onTerminal?: (path: string, terminal: TerminalInfo) => void;
  } & AskMoves,
) => {
  const list = () => (props.entries ?? props.queue).map(queueEntryOf);

  const at = () => {
    const current = props.current;

    const index = current
      ? props.queue.findIndex(
          (item) =>
            item.path === current.path && item.node.id === current.node.id,
        )
      : -1;

    return Math.max(index, 0);
  };

  const step = (by: number) => {
    const target = props.queue[at() + by];

    if (target) props.onPick(target);
  };

  return (
    <>
      <Show when={props.queue[at()]} keyed>
        {(shown) => (
          <>
            <button
              type="button"
              data-button="quiet"
              class="next-button"
              aria-label={copy.next(
                shown.node.name,
                shown.weight === "quick" ? copy.quick : copy.deep,
              )}
              onClick={() => props.onPick(shown)}
            >
              <span class="next-name">{shown.node.name}</span>
              <span class="next-weight">
                {shown.weight === "quick" ? copy.quick : copy.deep}
              </span>
            </button>
            <AskActions
              item={shown}
              onDismiss={props.onDismiss}
              done={props.done}
              onSnooze={props.onSnooze}
            />
          </>
        )}
      </Show>
      <span class="next-pager">
        <Show when={props.queue.length > 0}>
          <IconButton
            aria-label={copy.previousAsk}
            tooltip={copy.previousAsk}
            aria-disabled={inert(at() > 0)}
            onClick={() => step(-1)}
          >
            <Icon name="arrow-left" />
          </IconButton>
        </Show>
        <AskQueue
          entries={list()}
          now={props.now ?? Date.now}
          onOpen={(entry) => {
            if (entry.id !== null) {
              const picked = props.queue.find(
                (item) => item.path === entry.path && item.node.id === entry.id,
              );

              if (picked) props.onPick(picked);
            } else if (entry.terminal)
              props.onTerminal?.(entry.path, entry.terminal);
          }}
        />
        <Show when={props.queue.length > 0}>
          <IconButton
            aria-label={copy.nextAsk}
            tooltip={copy.nextAsk}
            aria-disabled={inert(at() < props.queue.length - 1)}
            onClick={() => step(1)}
          >
            <Icon name="arrow-right" />
          </IconButton>
        </Show>
      </span>
    </>
  );
};
