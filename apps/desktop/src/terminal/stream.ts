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

/** A parse cannot be interrupted, so a chunk is sized to take about this long: a typed echo waits behind at most one. */
const TARGET_PARSE_MS = 2;

/**
 * Parse time one display frame may spend on backlog. One chunk per frame caps a redraw-heavy TUI at about
 * `chunk × fps` bytes a second, and the screen trailed an OpenCode wheel flick by up to 0.7 s.
 * A chunk that takes longer than this still gets its own frame.
 */
const FRAME_PARSE_MS = 4;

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
  ...createBacklog(), after: null, restoring: false, parsing: false, spent: 0, chunk: MAX_CHUNK_BYTES, lost: false, skipBacklog: false, reported: 0,
});

const isOpen = (stream: Stream): boolean => stream.phase.kind !== "released";

const consumeJumpOnReturn = (holder: PumpHolder, stream: Stream): boolean => {
  if (!stream.skipBacklog || stream.restoring || waiting(stream) === 0 || document.visibilityState === "hidden") return false;

  stream.skipBacklog = false;

  return holder.emulator.jumpOnReturn === true && holder.emulator.isAtBottom() && holder.scrollPlace() === null;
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

  const drain = (id: string, holder: H, stream: Stream): void => {
    if (stream.restoring || stream.parsing || stream.after === null || !isOpen(stream)) return;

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

          // The Mac flood trace spends 13 ms p95 parsed→frame, so once the frame's parse budget is spent, yield to
          // rendering: timer-only rests can start several parses before a frame. xterm schedules the next write's
          // parse in a task, after this frame's render callbacks have run.
          if (waiting(stream) > 0 && stream.spent >= FRAME_PARSE_MS) {
            stream.spent = 0;
            requestAnimationFrame(() => {
              stream.parsing = false;

              if (isOpen(stream) && holder.stream === stream) settle(id, holder, stream);
            });

            return;
          }

          if (waiting(stream) === 0) stream.spent = 0;

          stream.parsing = false;

          // A gap delivered during the parse found `settle` returning early; nothing else will start its restore.
          // Backlog left in this frame's budget goes on at once, unless the drain loop is still running to take it.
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
      // The emulator kept its own size, not the PTY's.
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

    if (stream.lost) {
      stream.lost = false;
      void restore(id, holder, stream, false);
    } else {
      holder.emulator.setRestoring?.(false);
      drain(id, holder, stream);
    }
  };

  const settle = (id: string, holder: H, stream: Stream): void => {
    if (stream.parsing) return;

    if ((stream.lost && !stream.restoring) || consumeJumpOnReturn(holder, stream)) {
      stream.lost = false;
      stream.skipBacklog = false;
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

    if (holder.emulator.jumpOnReturn === true && document.visibilityState === "hidden") stream.skipBacklog = true;

    place(stream, message);
    settle(id, holder, stream);
  };

  /** Installs the Terminal's output subscription first, then asks for its screen, so no byte falls between them. */
  const attach = async (id: string, holder: H, stream: Stream): Promise<void> => {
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

  return { drain, restore, settle, receive, attach };
};
