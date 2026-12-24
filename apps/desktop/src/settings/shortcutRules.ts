import { CHORDS, LEADER, defaultPress, pressOf, shortcutLabel, CHORD_ROWS, LEADER_ROWS } from "../keys/chords";
import { copy } from "./copy";
import { appSettings, storedSettings } from "./preferences";

const fallbackQuickAdd = "alt+meta+KeyT";

const appScope = () => new Set(["meta+KeyN", "meta+shift+KeyN", "meta+KeyS", "meta+KeyT", "meta+KeyK", "meta+shift+KeyP", "meta+Slash", "meta+Comma", "meta+KeyB", "meta+shift+KeyT", fallbackQuickAdd, appSettings().quickAdd]);

const RESERVED = () => new Map([["meta+KeyQ", copy.quitApp], ["meta+KeyH", copy.hideApp], ["meta+Space", copy.spotlight], ["meta+Tab", copy.switchApps]]);

export const holderOf = (press: string, except = ""): string | undefined =>
  RESERVED().get(press)
  ?? CHORD_ROWS.find(row => row.name !== except && row.presses.includes(press))?.what
  ?? LEADER_ROWS.find(row => row.press.toLowerCase() === press.toLowerCase())?.what;

export const ownerOf = (press: string): string | undefined => RESERVED().get(press) ?? CHORD_ROWS.find(row => row.presses.includes(press))?.what;

export const isModifier = (event: KeyboardEvent) => ["Control", "Alt", "Meta", "Shift", "CapsLock"].includes(event.key) || event.isComposing;

export const checkRecorded = (name: string, event: KeyboardEvent): { press: string } | { refusal: string } => {
  if (!event.metaKey && !event.ctrlKey && !event.altKey) return { refusal: copy.shortcutModifier };

  const press = pressOf(event);
  const label = shortcutLabel(press, event.key);
  const holder = holderOf(press, name);

  if (holder) return { refusal: copy.shortcutRefusal(label, holder) };

  if (!appScope().has(press)) return { refusal: copy.shortcutTerminal(label) };

  return { press };
};

export const shortcutsWith = (name: string, press: string | null): Record<string, string> => {
  const { [name]: _gone, ...rest } = storedSettings().shortcuts;

  return press === null || press === defaultPress(name) ? rest : { ...rest, [name]: press };
};

export const checkFilePress = (name: string, press: string): string | null => {
  const holder = holderOf(press, name);

  if (holder) return copy.shortcutRefusal(shortcutLabel(press), holder);

  return appScope().has(press) ? null : copy.shortcutTerminal(shortcutLabel(press));
};
