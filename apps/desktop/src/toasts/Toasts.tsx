import { copy } from "./copy";
import { ToastProvider } from "../ui/Toast";
import { createPageVisible } from "../window/focus";
import { createEffect, createSignal, Show } from "solid-js";
import type { ToastQueue } from "./queue";
import "./styles.css";

/** UNL1: the notice line, one reserved line in the window bar left of Next. The newest card shows in it and `+N` opens the rest under it, so no card floats over content unasked. The shared Toast renders, times and announces each card; the library's own region is the only live region, so a wrapper never announces a card twice. */
export const Toasts = (props: { queue: ToastQueue }) => {
  const visible = createPageVisible();
  const [open, setOpen] = createSignal(false, { ownedWrite: true });
  const behind = () => Math.max(0, props.queue.toast.count() - 1);

  // The rest closes with its last card, so the next notice starts folded.
  createEffect(behind, (count) => { if (count === 0) setOpen(false); });

  return (
    <div class="notice-line">
      <div class="notice-line-slot" />
      <ToastProvider toast={props.queue.toast} label={copy.toastsRegion} pageHidden={!visible()} expanded={open()} />
      <Show when={behind() > 0}>
        <button type="button" data-button="quiet" class="notice-line-more" aria-expanded={open() ? "true" : "false"} aria-label={copy.noticesMoreLabel(behind())} onClick={() => { setOpen(!open()); }}>
          {copy.noticesMore(behind())}
        </button>
      </Show>
    </div>
  );
};
