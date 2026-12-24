import { createEffect, createMemo } from "solid-js";
import { CHORDS } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import { appSettings } from "../settings/preferences";
import type { Screens } from "../terminal/screens";
import { zoomText, type Zoom } from "../terminal/zoom";

export const createBubbleKeys = (bubble: { id: () => string; screens: () => Screens; body: () => HTMLElement | undefined; enabled: () => boolean; refit: () => void }) => {
  createEffect(createMemo(() => appSettings().fontSize), bubble.refit, { defer: true });

  const zoom = (key: Zoom) => (): void => { if (zoomText(bubble.screens(), appSettings().fontSize, key) !== null) bubble.refit(); };

  registerKeys({ kind: "region", element: bubble.body }, [
    { action: CHORDS["terminal.text-larger"], chords: ["Meta+[Shift]+=", "Meta+[Shift]++"], run: zoom("grow") },
    { action: CHORDS["terminal.text-smaller"], chords: ["Meta+-"], run: zoom("shrink") },
    { action: CHORDS["terminal.text-reset"], chords: ["Meta+0"], run: zoom("reset") },
  ].map(({ action, chords, run }) => ({
    action,
    ...chords && { chords },
    repeat: true as const,
    when: bubble.enabled,
    capture: (focus: Element | null) => ({
      available: () => bubble.enabled() && focus instanceof Element && bubble.body()?.contains(focus) === true,
      invoke: run,
    }),
  })));
};
