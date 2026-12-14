import { copy as appCopy } from "./copy";
import type { Emulator } from "./emulator";
import { clearBacklog } from "./chunks";
import type { Stream } from "./stream";
import type { IndexMap } from "./handles";

type Releasable = {
  incarnation: string | undefined;
  emulator: Emulator;
  stream: Stream | null;
  complete: boolean;
  host: HTMLElement | null;
};

/** U8892a: a hidden Terminal's emulator is disposed after this long unshown. */
export const HIDDEN_RELEASE_MS = 300_000;

/** Keeps a Terminal's screen for its next show, and lets go of its output subscription. */
export const createRelease = ({ shownTo, exited, disposed, holders, reconcile, forgetView }: { shownTo: IndexMap<number>; exited: (id: string) => boolean; disposed: () => boolean; holders: IndexMap<Releasable & { releaseTimer: ReturnType<typeof setTimeout> | null; stopClipboard: (() => void) | null; stopWatching: (() => void) | null }>; reconcile: () => void; forgetView?: (id: string) => void }) => {
  const release = async (id: string, holder: Releasable): Promise<void> => {
    const stream = holder.stream;

    if (!stream) return;

    if (stream.phase.kind === "placed" && stream.after !== null) {
      shownTo.set(id, stream.after);
    }

    const phase = stream.phase;

    stream.phase = { kind: "released" };
    clearBacklog(stream);
    holder.stream = null;

    try {
      await (phase.kind === "placed" ? phase.subscription.release() : undefined);
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      if (!disposed()) console.warn(appCopy.terminalOutputNotWatched(thrown.message));
    }
  };

  /** U8892: drops a Terminal's emulator and holder; a later `show` restores it from the Daemon's Output. */
  const discard = (id: string, forget: boolean): void => {
    const holder = holders.get(id);

    if (!holder) return;

    if (holder.releaseTimer) clearTimeout(holder.releaseTimer);

    holders.delete(id);
    void release(id, holder).then(reconcile);
    holder.stopClipboard?.();
    holder.stopWatching?.();
    holder.emulator.dispose();

    if (forget) {
      shownTo.delete(id);
      forgetView?.(id);
    }
  };

  const scheduleRelease = (id: string, holder: Releasable & { releaseTimer: ReturnType<typeof setTimeout> | null }): void => {
    if (holder.releaseTimer) clearTimeout(holder.releaseTimer);

    holder.releaseTimer = setTimeout(() => { if (holders.get(id) === holder && !holder.host) discard(id, false); }, HIDDEN_RELEASE_MS);
  };

  return { release, discard, scheduleRelease };
};
