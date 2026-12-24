import { CHORDS, LEADER, defaultPress, pressOf, shortcutLabel, CHORD_ROWS, LEADER_ROWS } from "../keys/chords";
import { copy } from "./copy";
import { storedSettings } from "./preferences";

const TEXT_PRESSES = new Set(["KeyA", "KeyC", "KeyV", "KeyX", "KeyZ", "Backspace", "Delete", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "shift+KeyZ", "shift+ArrowLeft", "shift+ArrowRight", "shift+ArrowUp", "shift+ArrowDown"].map(press => `meta+${press}`));

const recordablePress = (press: string): boolean => {
  const parts = press.split("+");

  return parts.includes("meta") && !parts.includes("ctrl") && !TEXT_PRESSES.has(press);
};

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

  if (holder) return { refusal: copy.chordIs(label, holder) };

  if (!recordablePress(press)) return { refusal: copy.shortcutTerminal(label) };

  return { press };
};

export const shortcutsWith = (name: string, press: string | null): Record<string, string> => {
  const { [name]: _gone, ...rest } = storedSettings().shortcuts;

  return press === null || press === defaultPress(name) ? rest : { ...rest, [name]: press };
};

export const checkFilePress = (name: string, press: string): string | null => {
  const holder = holderOf(press, name);

  if (holder) return copy.chordIs(shortcutLabel(press), holder);

  return recordablePress(press) ? null : copy.shortcutTerminal(shortcutLabel(press));
};
