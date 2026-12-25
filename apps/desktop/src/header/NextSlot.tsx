import { createEffect, createMemo, createSignal, onCleanup, Show, untrack, useContext } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { ReducedMotionContext } from "../app/reducedMotion";
import { AskQueue } from "../inbox/AskQueue";
import { queueEntryOf } from "../inbox/waitingAsks";
import { KindGlyph } from "../ink/KindGlyph";
import type { AttentionQueueItem, QueueItem } from "../rail/attention";
import { canLater } from "../rail/later";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { durationMs } from "../ui/reorderMotion";
import { byPointer, play } from "./barMotion";
import { copy } from "./copy";

export type AskMoves = {
  done: (item: QueueItem) => { offered: () => boolean; run: () => void } | undefined;
  onLater: (item: QueueItem, x: number, y: number) => void;
};

const inert = (on: boolean) => (on ? undefined : "true");

const keyOf = (item: QueueItem) => `${item.path}:${item.node.id}`;

const Words = (props: { item: QueueItem }) => <>
  <span class="next-name">{props.item.node.name}</span>
  <span class="next-ask">{props.item.status.label}</span>
  <span class="next-weight">{props.item.weight === "quick" ? copy.quick : copy.deep}</span>
</>;

type Leaving = { item: QueueItem; by: number; pinned: boolean };

export const NextSlot = (
  props: {
    queue: readonly QueueItem[];
    entries?: readonly AttentionQueueItem[];
    current?: QueueItem | null;
    now?: () => number;
    onPick: (item: QueueItem) => void;
    onTerminal?: (path: string, terminal: TerminalInfo) => void;
  } & AskMoves,
) => {
  const list = createMemo(() => (props.entries ?? props.queue).map(queueEntryOf));
  const reducedMotion = useContext(ReducedMotionContext);
  const travel = () => untrack(() => reducedMotion?.() ?? false) ? 0 : 1;
  const [pinned, setPinned] = createSignal<string | null>(null);
  const [leaving, setLeaving] = createSignal<Leaving | null>(null);
  const [cleared, setCleared] = createSignal(false);

  const at = createMemo(() => {
    const find = (key: string | null) => key === null ? -1 : props.queue.findIndex(item => keyOf(item) === key);
    const current = props.current ? find(keyOf(props.current)) : -1;

    return Math.max(current >= 0 ? current : find(pinned()), 0);
  });

  const shown = createMemo(() => props.queue[at()]);

  const shownKey = createMemo(() => {
    const item = shown();

    return item ? keyOf(item) : null;
  });

  let words: HTMLElement | undefined;
  let area: HTMLDivElement | undefined;
  let last: QueueItem | undefined;
  let by = 1;
  let finished: string | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  onCleanup(() => clearTimeout(timer));

  createEffect(shown, (item) => {
    const before = last;

    last = item;

    if (!before && item && untrack(cleared)) {
      clearTimeout(timer);
      setCleared(false);
    }

    if (!before || (item && keyOf(item) === keyOf(before))) return;

    const ticked = finished === keyOf(before);

    finished = null;
    clearTimeout(timer);

    if (!item) {
      setLeaving(null);
      setCleared(ticked);

      if (ticked) timer = setTimeout(() => setCleared(false), durationMs("--duration-copy"));

      return;
    }

    setCleared(false);

    if (untrack(pinned) !== null) setPinned(keyOf(item));

    if (!ticked && !byPointer()) {
      by = 1;
      setLeaving(null);

      return;
    }

    setLeaving({ item: before, by, pinned: ticked });
    timer = setTimeout(() => setLeaving(null), durationMs(ticked ? "--duration-tick" : "--duration-press"));
    by = 1;
  });

  createEffect(leaving, (gone, before) => {
    if (!words) return;

    if (gone && !gone.pinned) play(words, [{ opacity: 0, transform: `translateX(calc(${gone.by * travel()} * var(--space-2)))` }, { opacity: 1, transform: "none" }], "--duration-key");
    else if (!gone && before?.pinned) play(words, [{ opacity: 0, transform: `translateX(calc(${travel()} * var(--space-2)))` }, { opacity: 1, transform: "none" }], "--duration-key");
  });

  const step = (move: number) => {
    const target = props.queue[at() + move];

    if (!target) return;
    by = move;
    props.onPick(target);
  };

  const ticking = () => leaving()?.pinned === true;

  const finish = () => {
    const item = shown();

    if (!item || ticking()) return;

    const done = props.done(item);
    const key = keyOf(item);

    if (!done) return;

    finished = key;
    done.run();
    queueMicrotask(() => { if (finished === key && untrack(() => props.queue.some(entry => keyOf(entry) === key))) finished = null; });
  };

  const place = () => {
    const item = shown();
    const entries = list();
    const index = item ? entries.findIndex(entry => entry.path === item.path && entry.id === item.node.id) : -1;

    return entries.length > 1 && index >= 0 ? copy.place(index + 1, entries.length) : String(entries.length);
  };

  const hold = () => { if (pinned() === null) setPinned(shownKey()); };

  const release = () => {
    if (area && !area.matches(":hover") && !area.contains(document.activeElement)) setPinned(null);
  };

  return (
    <Show when={list().length > 0 || cleared()}>
      <div class="queue" role="group" aria-label={copy.queue} ref={area} data-lone={shown() || cleared() ? undefined : "true"} data-cleared={cleared() ? "true" : undefined}
        onPointerEnter={hold} onPointerLeave={release} onFocusIn={hold} onFocusOut={() => queueMicrotask(release)}>
        <Show when={!cleared()} fallback={<span class="queue-clear" role="status"><span class="next-tick"><Icon name="check" /></span>{copy.allClear}</span>}>
          <Show when={shown()}>{item => (
            <button type="button" class="next-button" data-button="quiet"
              aria-label={copy.next(item().node.name, item().weight === "quick" ? copy.quick : copy.deep)}
              onClick={() => props.onPick(item())}>
              <Show when={ticking()} fallback={<KindGlyph kind={item().status.kind} decorative />}><span class="next-tick"><Icon name="check" /></span></Show>
              <span class="next-words">
                <span class="next-line" ref={words} data-hidden={ticking() ? "true" : undefined}><Words item={item()} /></span>
                <Show when={leaving()} keyed>{gone => (
                  <span class="next-line next-leaving" aria-hidden="true" data-pinned={gone.pinned ? "true" : undefined} style={{ "--by": String((gone.pinned ? -1 : -gone.by) * travel()) }}><Words item={gone.item} /></span>
                )}</Show>
              </span>
            </button>
          )}</Show>
          <span class="next-pager">
            <Show when={props.queue.length > 1}>
              <IconButton aria-label={copy.previousAsk} tooltip={copy.previousAsk} aria-disabled={inert(at() > 0)} onClick={() => step(-1)}><Icon name="left" /></IconButton>
            </Show>
            <Show when={list().length > 1 || !shown()}>
              <AskQueue entries={list()} now={props.now ?? Date.now} count={place()} onOpen={(entry) => {
                if (entry.id !== null) {
                  const picked = props.queue.find((item) => item.path === entry.path && item.node.id === entry.id);

                  if (picked) props.onPick(picked);
                } else if (entry.terminal) props.onTerminal?.(entry.path, entry.terminal);
              }} />
            </Show>
            <Show when={props.queue.length > 1}>
              <IconButton aria-label={copy.nextAsk} tooltip={copy.nextAsk} aria-disabled={inert(at() < props.queue.length - 1)} onClick={() => step(1)}><Icon name="right" /></IconButton>
            </Show>
          </span>
          <Show when={shown()}>{item => (
            <span class="ask-actions">
              <IconButton aria-label={copy.snooze} tooltip={copy.snooze} aria-haspopup="menu" aria-disabled={inert(canLater(item().node))} onClick={event => { const box = event.currentTarget.getBoundingClientRect(); props.onLater(item(), box.left, box.bottom); }}><Icon name="clock" /></IconButton>
              <IconButton class="ask-done" aria-label={copy.settle} tooltip={copy.settle} aria-disabled={inert(props.done(item())?.offered() === true)} onClick={finish}><Icon name="check" /></IconButton>
            </span>
          )}</Show>
        </Show>
      </div>
    </Show>
  );
};
