import { RpcError } from "../app/seam";
import type { OutputMessage, OutputSubscription } from "../app/seam";
import { logFailure } from "../app/log";
import { refusedForNoId } from "./callId";
import type { ConnectedProject } from "../state/connectedProject";
import { fromBase64 } from "./base64";
import { clearBacklog, createBacklog, firstEnd, firstOffset, nextChunk, pushChunk, takeFirst, waiting } from "./chunks";
import type { Backlog } from "./chunks";
import { copy as appCopy } from "./copy";
import type { Emulator, ScrollPlace, Size } from "./emulator";
import type { Failures } from "./failures";
import { restoreScrollback } from "./scrollback";
import type { Watches } from "./watch";
import { VIEWED, type Handles } from "./handles";
import { isDoor } from "../state/doorNode";

const NOT_FOUND_CODE = -32001;

const isNotFound = (thrown: Error): boolean => thrown instanceof RpcError && thrown.code === NOT_FOUND_CODE;

const reportAttachFailure = (failures: Failures, id: string, thrown: Error, retry: () => void): void => {
  if (isNotFound(thrown)) {
    logFailure(appCopy.outputAttachLog, thrown);

    return;
  }

  failures.set(id, "output", appCopy.terminalOutputStopped(thrown.message), { started: true, retry });
};

const MAX_BUFFERED_BYTES = 1_048_576;

const TARGET_PARSE_MS = 2;

const FRAME_PARSE_MS = 4;

const FRAME_STALL_MS = 1000;

const MIN_CHUNK_BYTES = 512;

const MAX_CHUNK_BYTES = 8192;

const CONSUMED_STEP = 65_536;

type Phase =
  | { kind: "subscribing"; early: OutputMessage[] }
  | { kind: "placed"; subscription: OutputSubscription; start: number }
  | { kind: "released" };

export type Stream = Backlog & {
  phase: Phase;
  position: number;
  after: number | null;
  restoring: boolean;
  parsing: boolean;
  frameId: number | null;
  watchFrameId: number | null;
  frameScheduledAt: number | null;
  stalled: boolean;
  spent: number;
  chunk: number;
  lost: boolean;
  skipBacklog: boolean;
  reported: number;
};

export type PumpHolder = {
  incarnation: string | undefined;
  emulator: Emulator;
  stream: Stream | null;
  complete: boolean;
  resizeSize: Size | null;
  scrollPlace: () => ScrollPlace | null;
  syncScroll: () => void;
  restoringScroll: boolean;
  restoreToken: number;
};

export type PumpDeps<H extends PumpHolder> = {
  connected: ConnectedProject;
  failures: Failures;
  watches: Watches;
  handles: Handles;
  shownTo: { get(id: string): number | undefined };
  exited: (id: string) => boolean;
  acknowledge: (agentId: string) => void;
  reflow: (id: string, holder: H) => void;
};

export const createStream = (): Stream => ({
  phase: { kind: "subscribing", early: [] }, position: 0,
  ...createBacklog(), after: null, restoring: false, parsing: false, frameId: null, watchFrameId: null, frameScheduledAt: null, stalled: false, spent: 0, chunk: MAX_CHUNK_BYTES, lost: false, skipBacklog: false, reported: 0,
});

const isOpen = (stream: Stream): boolean => stream.phase.kind !== "released";

const canJump = (holder: PumpHolder): boolean =>
  holder.emulator.isAtBottom() && holder.scrollPlace() === null;

const consumeJumpOnReturn = (holder: PumpHolder, stream: Stream, away: boolean): boolean => {
  if (!stream.skipBacklog || stream.restoring || away) return false;

  if (waiting(stream) === 0 && !stream.lost) return false;

  stream.skipBacklog = false;

  return canJump(holder);
};

const reportConsumed = (stream: Stream, now: boolean): void => {
  if (stream.phase.kind !== "placed" || stream.after === null || stream.after <= stream.reported) return;

  if (!now && stream.after < stream.position && stream.after - stream.reported < CONSUMED_STEP) return;

  stream.reported = stream.after;
  stream.phase.subscription.consumed(stream.after);
};

export const place = (stream: Stream, message: OutputMessage): void => {
  if ("gap" in message) {
    clearBacklog(stream);
    stream.position = message.gap.to;
    stream.lost = true;

    return;
  }

  pushChunk(stream, stream.position, message);
  stream.position += message.length;

  while (stream.queued > MAX_BUFFERED_BYTES) {
    takeFirst(stream);
    stream.lost = true;
  }
};

const applySnapshot = <H extends PumpHolder>(
  id: string,
  holder: H,
  snapshot: { cols: number; rows: number; data: string; pictures?: Record<string, string> | null },
  reflow: (id: string, holder: H) => void,
): Promise<void> => new Promise<void>((resolve, reject) => {
  const target = holder.scrollPlace();
  const token = ++holder.restoreToken;

  holder.restoringScroll = true;

  try {
    if (holder.complete) holder.emulator.reset();

    holder.emulator.setSize({ cols: snapshot.cols, rows: snapshot.rows });
    holder.emulator.setPictures?.(snapshot.pictures);
    holder.resizeSize = { cols: snapshot.cols, rows: snapshot.rows };
    holder.emulator.write(fromBase64(snapshot.data), () => {
      if (token === holder.restoreToken) {
        holder.restoringScroll = false;

        if (target !== null) holder.emulator.restoreScroll?.(target);

        holder.syncScroll();
      }

      reflow(id, holder);
      resolve();
    });
  } catch (thrown) {
    if (token === holder.restoreToken) holder.restoringScroll = false;

    reject(thrown);
  }
});

const placeSubscription = (stream: Stream, subscription: OutputSubscription): void => {
  const early = stream.phase.kind === "subscribing" ? stream.phase.early : [];

  stream.phase = { kind: "placed", subscription, start: subscription.offset };
  stream.position = subscription.offset;
  stream.reported = subscription.offset;

  for (const message of early) place(stream, message);
};

const acknowledgeSelected = (rail: ConnectedProject["rail"], acknowledge: (agentId: string) => void, id: string): void => {
  const agent = rail.nodes.find(node => isDoor(node) && node.terminal_id === id);

  if (agent && rail.shouldAcknowledgeAlerts() && rail.selected() === agent.id) acknowledge(agent.id);
};

export const createPump = <H extends PumpHolder>({ connected, failures, watches, handles, shownTo, exited, acknowledge, reflow }: PumpDeps<H>) => {
  const { app, rail } = connected;
  const active = new Map<string, { holder: H; stream: Stream }>();

  const isAway = (): boolean => document.visibilityState === "hidden";

  const dropHeldBacklog = (stream: Stream): void => {
    clearBacklog(stream);
    stream.after = stream.position;
    stream.lost = true;
    stream.skipBacklog = true;
    reportConsumed(stream, true);
  };

  const frameStalled = (stream: Stream): boolean =>
    stream.frameScheduledAt !== null && performance.now() - stream.frameScheduledAt >= FRAME_STALL_MS;

  const shouldDrop = (holder: PumpHolder, stream: Stream): boolean => {
    if (!canJump(holder)) return false;

    if (frameStalled(stream)) stream.stalled = true;

    return isAway() || stream.stalled;
  };

  const finishFrame = (id: string, holder: H, stream: Stream, scheduledAt: number, yielded: boolean): void => {
    if (yielded) {
      stream.frameId = null;
      stream.parsing = false;
    } else {
      stream.watchFrameId = null;
    }

    stream.frameScheduledAt = null;
    stream.stalled = false;

    if (performance.now() - scheduledAt >= FRAME_STALL_MS && (waiting(stream) > 0 || stream.lost) && canJump(holder)) {
      stream.skipBacklog = true;
    }

    if (isOpen(stream) && holder.stream === stream) settle(id, holder, stream);
  };

  const watchFrame = (id: string, holder: H, stream: Stream): void => {
    if (stream.frameId !== null || stream.watchFrameId !== null || stream.frameScheduledAt !== null) return;

    const scheduledAt = performance.now();

    stream.frameScheduledAt = scheduledAt;
    stream.watchFrameId = requestAnimationFrame(() => finishFrame(id, holder, stream, scheduledAt, false));
  };

  const onReturn = (): void => {
    if (isAway()) return;

    for (const [id, entry] of active) {
      if (!isOpen(entry.stream) || entry.holder.stream !== entry.stream) {
        active.delete(id);

        continue;
      }

      if (entry.stream.frameId !== null) {
        cancelAnimationFrame(entry.stream.frameId);
        entry.stream.frameId = null;
        entry.stream.parsing = false;
      }

      if (entry.stream.watchFrameId !== null) {
        cancelAnimationFrame(entry.stream.watchFrameId);
        entry.stream.watchFrameId = null;
      }

      entry.stream.frameScheduledAt = null;
      entry.stream.stalled = false;
      settle(id, entry.holder, entry.stream);
    }
  };

  const onVisibility = (): void => { if (document.visibilityState !== "hidden") onReturn(); };

  // listener-owner: removed in pump.dispose()
  document.addEventListener("visibilitychange", onVisibility);

  const drain = (id: string, holder: H, stream: Stream): void => {
    if (stream.restoring || stream.parsing || stream.after === null || !isOpen(stream)) return;

    if (shouldDrop(holder, stream)) {
      dropHeldBacklog(stream);

      return;
    }

    while (waiting(stream) > 0) {
      if (firstEnd(stream) <= stream.after) {
        takeFirst(stream);

        continue;
      }

      if ((firstOffset(stream) ?? 0) > stream.after) {
        void restore(id, holder, stream, false);

        return;
      }

      const bytes = nextChunk(stream, stream.after, stream.chunk);

      stream.after += bytes.length;

      stream.parsing = true;

      const started = performance.now();
      let inline = true;

      try {
        holder.emulator.write(bytes, () => {
          const took = holder.emulator.parsesOffThread === true ? 0 : performance.now() - started;

          if (took > 0) stream.chunk = Math.round(Math.min(MAX_CHUNK_BYTES, Math.max(MIN_CHUNK_BYTES, bytes.length * TARGET_PARSE_MS / took)));

          reportConsumed(stream, false);

          stream.spent += took;

          if (waiting(stream) > 0 && stream.spent >= FRAME_PARSE_MS) {
            stream.spent = 0;

            if (stream.frameId !== null) cancelAnimationFrame(stream.frameId);

            if (stream.watchFrameId !== null) {
              cancelAnimationFrame(stream.watchFrameId);
              stream.watchFrameId = null;
            }

            const scheduledAt = performance.now();

            stream.frameScheduledAt = scheduledAt;
            stream.frameId = requestAnimationFrame(() => finishFrame(id, holder, stream, scheduledAt, true));

            return;
          }

          if (waiting(stream) === 0) stream.spent = 0;

          watchFrame(id, holder, stream);

          stream.parsing = false;

          if ((stream.lost || (waiting(stream) > 0 && !inline)) && isOpen(stream) && holder.stream === stream) settle(id, holder, stream);
        });
        inline = false;
      } catch (thrown) {
        if (!(thrown instanceof Error)) throw thrown;

        stream.parsing = false;
        failures.set(id, "output", appCopy.terminalOutputStopped(thrown.message), { started: false });
      }

      if (stream.parsing) return;
    }
  };

  const load = async (id: string, holder: H, stream: Stream): Promise<boolean> => {
    const retained = await restoreScrollback(
      connected, id, holder.incarnation, holder.emulator, holder.complete, shownTo.get(id),
      () => isOpen(stream) && stream.after === null && !stream.lost,
    );

    if (!isOpen(stream) || refusedForNoId("terminal.snapshot", id)) return false;

    if (retained !== null) {
      holder.resizeSize = null;
      stream.after = retained;
      reflow(id, holder);

      return true;
    }

    const snapshot = await app.rpc("terminal.snapshot", { id });

    if (!isOpen(stream)) return false;

    await applySnapshot(id, holder, snapshot, reflow);

    if (!isOpen(stream)) return false;

    stream.after = snapshot.after;

    return true;
  };

  const restoreFailed = (id: string, holder: H, stream: Stream, thrown: Error, started: boolean): void => {
    failures.set(id, "snapshot", appCopy.terminalRestoreFailed(thrown.message), {
      started,
      retry: () => {
        if (isOpen(stream) && !stream.restoring) void restore(id, holder, stream, true);
      },
    });

    if (!holder.complete) stream.after = firstOffset(stream) ?? (stream.phase.kind === "placed" ? stream.phase.start : 0);

    stream.restoring = false;

    if (!holder.complete) drain(id, holder, stream);
  };

  const restore = async (id: string, holder: H, stream: Stream, started: boolean): Promise<void> => {
    if (stream.restoring || !isOpen(stream)) return;

    stream.restoring = true;
    holder.emulator.setRestoring?.(true);

    try {
      if (!(await load(id, holder, stream))) {
        holder.emulator.setRestoring?.(false);

        return;
      }

      holder.complete = true;
      reportConsumed(stream, true);
      failures.set(id, "snapshot", null);
      acknowledgeSelected(rail, acknowledge, id);
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      holder.emulator.setRestoring?.(false);

      if (isOpen(stream)) restoreFailed(id, holder, stream, thrown, started);

      return;
    }

    stream.restoring = false;

    if (shouldDrop(holder, stream)) {
      holder.emulator.setRestoring?.(false);

      if (stream.lost || stream.skipBacklog || waiting(stream) > 0) dropHeldBacklog(stream);

      return;
    }

    if (stream.lost) {
      stream.lost = false;
      void restore(id, holder, stream, false);
    } else {
      holder.emulator.setRestoring?.(false);
      drain(id, holder, stream);
    }
  };

  const settle = (id: string, holder: H, stream: Stream): void => {
    if (stream.restoring || stream.parsing) return;

    if (shouldDrop(holder, stream)) {
      dropHeldBacklog(stream);

      return;
    }

    if (stream.lost || consumeJumpOnReturn(holder, stream, isAway())) {
      stream.lost = false;
      stream.skipBacklog = false;
      clearBacklog(stream);
      void restore(id, holder, stream, false);
    } else drain(id, holder, stream);
  };

  const receive = (id: string, holder: H, stream: Stream, message: OutputMessage): void => {
    if (!isOpen(stream) || holder.stream !== stream) return;

    if (!("gap" in message)) holder.emulator.outputArrived?.(message);

    if (stream.phase.kind === "subscribing") {
      stream.phase.early.push(message);

      return;
    }

    if (!handles.flag(id, VIEWED)) watches.markUnseen(id, true);

    if (isAway() && canJump(holder)) stream.skipBacklog = true;

    place(stream, message);
    settle(id, holder, stream);
  };

  const attach = async (id: string, holder: H, stream: Stream): Promise<void> => {
    active.set(id, { holder, stream });

    try {
      if (watches.watching(id)) await watches.stop(id);

      if (!exited(id)) {
        failures.set(id, "output", null);

        const subscription = await watches.subscribe(id, (message) => receive(id, holder, stream, message), () => isOpen(stream));

        if (!isOpen(stream) || subscription === null) {
          holder.emulator.setRestoring?.(false);
          await subscription?.release();

          return;
        }

        placeSubscription(stream, subscription);
      }
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      if (!isOpen(stream)) return;

      reportAttachFailure(failures, id, thrown, () => {
        if (isOpen(stream)) void attach(id, holder, stream);
      });
    }

    if (isOpen(stream)) void restore(id, holder, stream, true);
    else holder.emulator.setRestoring?.(false);
  };

  const dispose = (): void => {
    document.removeEventListener("visibilitychange", onVisibility);

    for (const { stream } of active.values()) {
      if (stream.frameId !== null) {
        cancelAnimationFrame(stream.frameId);
        stream.frameId = null;
      }

      if (stream.watchFrameId !== null) {
        cancelAnimationFrame(stream.watchFrameId);
        stream.watchFrameId = null;
      }

      stream.frameScheduledAt = null;
    }

    active.clear();
  };

  return { drain, restore, settle, receive, attach, dispose };
};
