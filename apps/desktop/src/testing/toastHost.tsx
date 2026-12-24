import { onCleanup, untrack } from "solid-js";
import { watchDeletions } from "../toasts/deletions";
import type { JSX } from "@solidjs/web";
import { createToastQueue } from "../toasts/queue";
import { ToastQueueContext } from "../ink/messageToast";
import { Toasts } from "../toasts/Toasts";

export const ToastHost = (props: { children: JSX.Element; undo?: Parameters<typeof watchDeletions>[0] | undefined }) => {
  const queue = createToastQueue(() => true, () => {});
  const undo = untrack(() => props.undo);
  const stop = undo ? watchDeletions(undo, queue, "/p") : undefined;
  onCleanup(() => stop?.());

  return (
    <ToastQueueContext value={queue}>
      {props.children}
      <Toasts queue={queue} />
    </ToastQueueContext>
  );
};
