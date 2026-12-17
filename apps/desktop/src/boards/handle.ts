export const RUBBER_BAND = 0.3;

export const FLICK_PX_PER_MS = 0.5;

export const SPEED_WINDOW_MS = 100;

export const DRAG_START_PX = 3;

export type Sample = { t: number; y: number };

export const bounded = (raw: number, end: number): number => {
  if (raw < 0) return raw * RUBBER_BAND;

  if (raw > end) return end + (raw - end) * RUBBER_BAND;

  return raw;
};

export const speedOf = (samples: readonly Sample[], releasedAt: number): number => {
  const recent = samples.filter(sample => sample.t >= releasedAt - SPEED_WINDOW_MS);
  const first = recent[0];
  const last = recent[recent.length - 1];

  if (first === undefined || last === undefined || last.t === first.t) return 0;

  return (last.y - first.y) / (last.t - first.t);
};

export const opensOnRelease = (speed: number, progress: number): boolean => {
  if (Math.abs(speed) >= FLICK_PX_PER_MS) return speed > 0;

  return progress >= 0.5;
};
