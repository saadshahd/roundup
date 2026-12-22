import { focusTarget } from "../keys/focus";

export const selectedRailRow = (): HTMLElement | null => focusTarget("rail.selected") ?? null;
