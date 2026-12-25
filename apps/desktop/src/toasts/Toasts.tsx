import { copy } from "./copy";
import { ToastProvider } from "../ui/Toast";
import { createEffect, createSignal, Show } from "solid-js";
import { Tip } from "../ui/Tip";
import type { ToastQueue } from "./queue";
import "./styles.css";

export const Toasts = (props: { queue: ToastQueue }) => {
  const [open, setOpen] = createSignal(false, { ownedWrite: true });
  const behind = () => Math.max(0, props.queue.toast.count() - 1);

  createEffect(behind, (count) => { if (count === 0) setOpen(false); });

  return (
    <div class="notice-line" data-open={open() ? "" : undefined}>
      <div class="notice-line-slot" />
      <ToastProvider toast={props.queue.toast} label={copy.toastsRegion} expanded={open()} more={
        <Show when={behind() > 0}>
          <Tip below kind="fixed" name={copy.noticesMoreTip} text={copy.noticesMoreLabel(behind())}>
            {(trigger) => <button {...trigger({ onMouseDown: (event) => event.preventDefault(), onClick: () => { setOpen(!open()); } })} type="button" data-button="quiet" class="app-toast-part notice-line-more" aria-expanded={open() ? "true" : "false"} aria-label={copy.noticesMoreLabel(behind())}>
              {copy.noticesMore(behind())}
            </button>}
          </Tip>
        </Show>
      } />
    </div>
  );
};
