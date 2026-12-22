import { copy } from "./copy";

export const Reopen = (props: { onReopen: () => void; busy: boolean; stuck: boolean }) => (
  <button data-button="quiet" class="word" aria-disabled={props.busy ? "true" : undefined} onClick={() => { if (!props.busy) props.onReopen(); }}>{props.stuck ? copy.stopStuckDaemon : copy.reopen}</button>
);
