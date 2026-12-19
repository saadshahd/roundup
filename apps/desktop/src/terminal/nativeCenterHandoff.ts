export type CenterSurface = {
  readonly host: HTMLElement | null;
  readonly attached: boolean;
  readonly parked: boolean;
  readonly disposed: boolean;
  readonly nativeVisible: boolean;
  readonly hideNow: () => void;
};

let active: CenterSurface | null = null;

let handoff: CenterSurface | null = null;

let handoffHost: HTMLElement | null = null;

let pendingHide: CenterSurface | null = null;

let pendingHideHost: HTMLElement | null = null;

const clearFlagIfUnbacked = (host: HTMLElement | null): void => {
  if (!host || host.dataset.gpuTerminal !== "true") return;

  if (active && active.host === host && active.nativeVisible) return;

  delete host.dataset.gpuTerminal;
};

const flushHandoff = (clearHost = true): void => {
  const outgoing = handoff;
  const host = handoffHost;

  handoff = null;
  handoffHost = null;

  if (pendingHide === outgoing) {
    pendingHide = null;
    pendingHideHost = null;
  }

  if (clearHost) clearFlagIfUnbacked(host);

  outgoing?.hideNow();
};

const schedulePendingHide = (surface: CenterSurface, host: HTMLElement): void => {
  pendingHide = surface;
  pendingHideHost = host;
  queueMicrotask(() => queueMicrotask(() => {
    if (pendingHide !== surface) return;

    pendingHide = null;
    pendingHideHost = null;

    if (handoff === surface) {
      handoff = null;
      handoffHost = null;
    }

    clearFlagIfUnbacked(host);
    surface.hideNow();
  }));
};

export const hasLiveCenterBacking = (state: CenterSurface): boolean =>
  state.nativeVisible
  || (handoff !== null && handoff !== state && handoff.nativeVisible && handoffHost === state.host);

export const claimCenterSlot = (state: CenterSurface, host: HTMLElement): void => {
  if (pendingHide !== null) {
    if (pendingHideHost === host) {
      pendingHide = null;
      pendingHideHost = null;
    } else {
      flushHandoff(true);
    }
  }

  if (active !== null && active !== state) {
    const previous = active;

    active = null;

    if (previous.host === host && previous.nativeVisible && previous.attached) {
      if (handoff !== null && handoff !== previous) flushHandoff(false);

      handoff = previous;
      handoffHost = host;
    } else {
      previous.hideNow();
    }
  }

  active = state;
};

export const completeCenterReveal = (state: CenterSurface): void => {
  if (active === null && !state.parked && !state.disposed) active = state;

  if (handoff !== null && handoff !== state) flushHandoff(false);
};

export const deferCenterPark = (state: CenterSurface, host: HTMLElement): boolean => {
  if (handoff === state && state.nativeVisible && state.attached) {
    return true;
  }

  if (active === state && state.nativeVisible && state.attached) {
    active = null;

    if (handoff !== null && handoff !== state) flushHandoff(false);

    handoff = state;
    handoffHost = host;
    schedulePendingHide(state, host);

    return true;
  }

  if (active === state) active = null;

  if (handoff !== null && handoff !== state && handoffHost === host) {
    schedulePendingHide(handoff, host);
  }

  return false;
};

export const releaseCenterSurface = (state: CenterSurface): void => {
  if (active === state) {
    active = null;

    if (handoff !== null && handoff !== state && handoffHost === state.host) flushHandoff(true);
  }

  if (pendingHide === state) {
    pendingHide = null;
    pendingHideHost = null;
  }

  if (handoff === state) {
    const host = handoffHost;

    handoff = null;
    handoffHost = null;
    clearFlagIfUnbacked(host);
  }
};
