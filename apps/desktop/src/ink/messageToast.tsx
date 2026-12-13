import { Show, createContext, createEffect, createMemo, createRoot, createUniqueId, mapArray, onCleanup, runWithOwner, untrack, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ErrorLine } from "./ErrorLine";
import type { ActivationSource } from "../keys/registry";
import type { Kind } from "@contracts/Kind";
import { RecoveryButtons, type Dismissible } from "./recovery";

/** What an event of U410 asks for. `key` is the acting Agent, so its repeats replace its Toast; `open` answers a failure line, or `null`. */
export type Candidate = {
  key: string;
  /** Original Project and owning surface, captured by the producer. */
  project?: string;
  /** P3557c: the item a failure of `open` is about, such as `todo:7`; the same item opening again, deleted or saved clears that failure. */
  item: string;
  kind: Kind;
  name: string;
  line: string;
  /** U413: this event is for the Agent the user has selected. */
  selected: boolean;
  /** U5232c: the owner turned `Sound` off for this Kind. */
  silent?: boolean;
  /** U9681b: the Agent or Todo it names is gone, so a queued Toast shows nothing. */
  gone?: () => boolean;
  open: (source: ActivationSource) => Promise<string | null> | string | null;
};

/** U7310d: a message card has no time; `closed` answers the user closing the card. */
export type MessageCard = { id: string; body: () => JSX.Element; closed: () => void; started: boolean; /** U9657a: the card leaves after the Toast's own time, with its bar. */ timed?: boolean };

/** U8004d: whether the user started the work that failed (a key, click, drag or paste they made, a Retry they pressed included); a message of work they did not start goes to the App log and shows nothing. */
export type Started = { started: boolean };

/** U7310d: what a view needs of the App's Toast queue: it shows a card, and the returned call takes the card down. */
export type MessageQueue = { message(card: MessageCard): () => void; /** U8047d: a card for something that happened because of what the user did; the App's queue has it. */ notify?: ((candidate: Candidate) => void) | undefined; /** U7471a: text a view's failure starts with when the card shows; empty when the view's Project is shown. */ origin?: () => string };

/** U7471a: the queue a Project's views reach: a failure raised while the Project is not shown starts with its name and ` · `. */
export const projectMessageQueue = (queue: MessageQueue, name: string, shown: () => boolean): MessageQueue => ({ message: card => queue.message(card), notify: queue.notify, origin: () => (shown() ? "" : `${name} · `) });

/** The App's Toast queue, as the views under it reach it. */
export const ToastQueueContext = createContext<MessageQueue | null>(null);

/** A failure line: its message, Dismiss, recover action and extra controls. A status or notice is no toast (U7310d). */
type FailureLine = Dismissible & { message: string | null | false | undefined; content?: JSX.Element; details?: string | null | undefined; action?: JSX.Element; class?: string; notice?: boolean | undefined };

/** U7314h: a card's body: the whole message as its title, the line's text and its Retry and Dismiss. */
export const MessageBody = (props: FailureLine) => (
  // U8004c: the card wraps the message whole, so no title repeats it.
  <div class={`message-body${props.class ? ` ${props.class}` : ""}`}>
    <Show when={props.message}>{message => <ErrorLine message={message()} content={props.content} notice={props.notice} details={props.details} />}</Show>
    <div class="message-actions">{props.action}<RecoveryButtons recover={props.recover} dismiss={props.dismiss} dismissIn={props.dismissIn} report={!props.notice && props.message} /></div>
  </div>
);

/**
 * U7310d: a failure a view shows beside its content shows as one card in the App's Toast region, with the line's own text, Dismiss and recover action, and holds no place in the view.
 * A failure stays until the user dismisses it or its cause clears; a status or notice stays in its view. A new message is a new card, and closing the card runs the line's `dismiss`.
 * Pass the line's changing parts as getters, as a component's props are.
 */
export const createMessageToast = (line: FailureLine & Started, queue: MessageQueue | null = useContext(ToastQueueContext)): void => {
  if (!queue) throw new Error("no toast region: a view showed a message outside the App's Toast queue");

  const id = createUniqueId();
  // The line is made under the view's owner, so it ends with the view; the card only shows it.

  const text = createMemo(() => line.message || null);

  // The origin is read once per message, so a card showing keeps its text when the user switches Project.
  const full = createMemo(() => {
    const message = text();

    return message ? `${untrack(() => queue.origin?.()) ?? ""}${message}` : null;
  });

  const body = <MessageBody {...line} message={full()} />;

  createEffect(text, shown => {
    if (!shown) return undefined;

    const card: MessageCard = { id, body: () => body, closed: () => line.dismiss(), started: line.started };

    return queue.message(card);
  });
};

/** A message toast that outlives the view that made it while it shows: the view's end ends it only when it shows nothing, else it ends once it does. */
export const createLastingMessageToast = (line: FailureLine & Started, queue: MessageQueue | null = useContext(ToastQueueContext)): void => {
  let viewEnded = false;

  const end = runWithOwner(null, () => createRoot(dispose => {
    createMessageToast(line, queue);
    createEffect(() => line.message, shown => { if (!shown && viewEnded) dispose(); });

    return dispose;
  }));

  onCleanup(() => {
    viewEnded = true;

    if (!untrack(() => line.message)) end();
  });
};

/** A toast per failure in a list, each living as long as its failure is in the list. Pass the queue where the caller sits above the App's Toast context. */
export const createMessageToasts = <T,>(failures: () => readonly T[], line: (failure: T) => FailureLine & Started, queue: MessageQueue | null = useContext(ToastQueueContext)): void => {
  // The memo only keeps the mapping read, so each failure's toast lives and goes with it.
  const _toasts = createMemo(mapArray(failures, failure => createMessageToast(line(failure), queue)));
};
