const FRAME_STALL_MS = 1000;

export type Frames = {
  frameId: number | null;
  watchFrameId: number | null;
  frameScheduledAt: number | null;
  stalled: boolean;
};

export const createFrames = (): Frames => ({ frameId: null, watchFrameId: null, frameScheduledAt: null, stalled: false });

const cancelFrames = (frames: Frames): void => {
  if (frames.frameId !== null) cancelAnimationFrame(frames.frameId);

  if (frames.watchFrameId !== null) cancelAnimationFrame(frames.watchFrameId);

  frames.frameId = null;
  frames.watchFrameId = null;
};

export const clearFrames = (frames: Frames): void => {
  cancelFrames(frames);
  frames.frameScheduledAt = null;
  frames.stalled = false;
};

const schedule = (frames: Frames, slot: "frameId" | "watchFrameId", ran: (late: boolean) => void): void => {
  const scheduledAt = performance.now();

  frames.frameScheduledAt = scheduledAt;
  frames[slot] = requestAnimationFrame(() => {
    frames[slot] = null;
    frames.frameScheduledAt = null;
    frames.stalled = false;
    ran(performance.now() - scheduledAt >= FRAME_STALL_MS);
  });
};

export const yieldFrame = (frames: Frames, ran: (late: boolean) => void): void => {
  cancelFrames(frames);
  schedule(frames, "frameId", ran);
};

export const watchFrame = (frames: Frames, ran: (late: boolean) => void): void => {
  if (frames.frameId !== null || frames.watchFrameId !== null || frames.frameScheduledAt !== null) return;

  schedule(frames, "watchFrameId", ran);
};

export const stalledFrames = (frames: Frames): boolean => {
  if (frames.frameScheduledAt !== null && performance.now() - frames.frameScheduledAt >= FRAME_STALL_MS) frames.stalled = true;

  return frames.stalled;
};
