import { saveAppSettings } from "../settings/preferences";
import { copy } from "./copy";
import { DEFAULT_FONT_SIZE, MIN_FONT_SIZE, MAX_FONT_SIZE } from "./fontSize";
import type { Screens } from "./screens";

export type Zoom = "grow" | "shrink" | "reset";

export const zoomText = (screens: Pick<Screens, "setFontSize">, current: number, key: Zoom): number | null => {
  const next = key === "reset" ? DEFAULT_FONT_SIZE : Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, current + (key === "grow" ? 1 : -1)));

  if (next === current && key !== "reset") return null;

  screens.setFontSize(next);
  void saveAppSettings({ fontSize: next }).then(cause => { if (cause !== null) console.warn(copy.terminalZoomNotKept(cause)); });

  return next;
};
