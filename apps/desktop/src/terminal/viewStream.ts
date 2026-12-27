import type { OutputMessage, OutputSubscription } from "../app/seam";
import { copy as appCopy } from "./copy";
import type { EmulatorView } from "./emulator";
import { acknowledgeSelected, isOpen, placeSubscription, reportAttachFailure, reportConsumed, subscribeOutput } from "./stream";
import type { PumpDeps, PumpHolder, Stream } from "./stream";

export const createViewPump = <H extends PumpHolder>({ connected, failures, unread, acknowledge, reflow }: Pick<PumpDeps<H>, "connected" | "failures" | "unread" | "acknowledge" | "reflow">) => {
  const { app, rail } = connected;

  const settle = (id: string, holder: H, stream: Stream, view: EmulatorView, end: number): void => {
    if (!isOpen(stream) || holder.stream !== stream) return;

    reportConsumed(stream, end);

    const place = view.place();

    if (holder.complete || !place) return;

    holder.resizeSize = { cols: place.cols, rows: place.rows };
    holder.complete = true;
    holder.emulator.redraw?.();

    holder.syncScroll();
    acknowledgeSelected(rail, acknowledge, id);
    reflow(id, holder);
  };

  const receive = (id: string, holder: H, stream: Stream, view: EmulatorView, message: OutputMessage): void => {
    if (!isOpen(stream) || holder.stream !== stream) return;

    if (stream.phase.kind === "subscribing") {
      stream.phase.early.push(message);

      return;
    }

    if ("gap" in message) {
      holder.emulator.reset();
      stream.position = stream.reported = message.gap.to;

      return;
    }

    holder.emulator.outputArrived?.(message);

    if (holder.complete) unread.mark(id);

    const end = stream.position += message.length;

    try {
      holder.emulator.write(message, () => settle(id, holder, stream, view, end));
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      failures.set(id, "output", appCopy.terminalOutputStopped(thrown.message), { started: false });
    }
  };

  const connect = (id: string, view: EmulatorView, subscription: OutputSubscription): void => {
    view.connect({
      scroll: (line) => subscription.scroll(line),
      text: async (from, to) => (await app.rpc("terminal.text", { id, from, to })).text,
      turns: () => app.rpc("terminal.turns", { id }),
    });
  };

  const attach = async (id: string, holder: H, stream: Stream, view: EmulatorView): Promise<void> => {
    try {
      failures.set(id, "output", null);

      const subscription = await subscribeOutput(app, id, (message) => receive(id, holder, stream, view, message), () => isOpen(stream), { line: holder.scrollPlace()?.line });

      if (!isOpen(stream) || subscription === null) {
        await subscription?.release();

        return;
      }

      connect(id, view, subscription);

      for (const message of placeSubscription(stream, subscription)) receive(id, holder, stream, view, message);
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      if (isOpen(stream)) reportAttachFailure(failures, id, thrown, () => {
        if (isOpen(stream)) void attach(id, holder, stream, view);
      });
    }
  };

  return { attach };
};
