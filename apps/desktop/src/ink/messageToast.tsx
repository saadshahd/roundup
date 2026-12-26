import { Show, createContext, createEffect, createMemo, createRoot, createUniqueId, mapArray, onCleanup, runWithOwner, untrack, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ErrorLine } from "./ErrorLine";
import type { ActivationSource } from "../keys/registry";
import type { Kind } from "@contracts/Kind";
import { requestFeedback } from "../feedbackRequest";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import { Icon } from "./Icon";
import { KindGlyph } from "./KindGlyph";
import { RecoveryButtons, type Dismissible } from "./recovery";

export type Candidate = {
  key: string;
  project?: string;
  item: string;
  kind: Kind;
  name: string;
  line: string;
  selected: boolean;
  silent?: boolean;
  soundOnly?: boolean;
  gone?: () => boolean;
  open: (source: ActivationSource) => Promise<string | null> | string | null;
};

export type MessageCard = { id: string; body: () => JSX.Element; closed: () => void; started: boolean; timed?: boolean; text?: string };

export type Started = { started: boolean };

export type MessageQueue = { message(card: MessageCard): () => void; notify?: ((candidate: Candidate) => void) | undefined; origin?: () => string };

export const projectMessageQueue = (queue: MessageQueue, name: string, shown: () => boolean): MessageQueue => ({ message: card => queue.message(card), notify: queue.notify, origin: () => (shown() ? "" : `${name} · `) });

export const ToastQueueContext = createContext<MessageQueue | null>(null);

type FailureLine = Dismissible & { message: string | null | false | undefined; content?: JSX.Element; details?: string | null | undefined; action?: JSX.Element; class?: string; notice?: boolean | undefined };

export const MessageBody = (props: Omit<FailureLine, "dismiss" | "dismissIn">) => (
  <div class={`message-body${props.class ? ` ${props.class}` : ""}`}>
    <Show when={props.message}>{message => <>
      <Show when={!props.notice}><span class="message-glyph"><KindGlyph kind="error" decorative /></span></Show>
      <ErrorLine message={message()} content={props.content} notice={props.notice} details={props.details} live="off" below plain />
    </>}</Show>
    <div class="message-actions">
      {props.action}
      <RecoveryButtons recover={props.recover} />
      <Show when={!props.notice && props.message}>{text => <IconButton aria-label={copy.report} tooltip={copy.report} below data-report-failure onMouseDown={event => event.preventDefault()} onClick={() => requestFeedback({ kind: "error", text: text() })}><Icon name="bug" /></IconButton>}</Show>
    </div>
  </div>
);

export const createMessageToast = (line: FailureLine & Started, queue: MessageQueue | null = useContext(ToastQueueContext)): void => {
  if (!queue) throw new Error("no toast region: a view showed a message outside the App's Toast queue");

  const id = createUniqueId();

  const text = createMemo(() => line.message || null);

  const full = createMemo(() => {
    const message = text();

    return message ? `${untrack(() => queue.origin?.()) ?? ""}${message}` : null;
  });

  const body = <MessageBody {...line} message={full()} />;

  createEffect(text, shown => {
    if (!shown) return undefined;

    const card: MessageCard = { id, body: () => body, closed: () => line.dismiss(), started: line.started, text: full() ?? "" };

    return queue.message(card);
  });
};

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

export const createMessageToasts = <T,>(failures: () => readonly T[], line: (failure: T) => FailureLine & Started, queue: MessageQueue | null = useContext(ToastQueueContext)): void => {
  const _toasts = createMemo(mapArray(failures, failure => createMessageToast(line(failure), queue)));
};
