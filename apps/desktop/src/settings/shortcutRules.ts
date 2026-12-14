import { CHORDS, LEADER, defaultPress, pressOf, shortcutLabel, CHORD_ROWS, LEADER_ROWS } from "../keys/chords";
import { copy } from "./copy";
import { appSettings, storedSettings } from "./preferences";

const fallbackQuickAdd = "alt+meta+KeyT";

/** U5239d: the only chords a focused Terminal leaves to the App (U2241); every other `⌃`, `⌥` or `⌘` chord is the Terminal's. */
const appScope = () => new Set(["meta+KeyN", "meta+shift+KeyN", "meta+KeyS", "meta+KeyT", "meta+KeyK", "meta+shift+KeyP", "meta+Slash", "meta+Comma", "ctrl+meta+KeyJ", "meta+KeyB", "meta+shift+KeyT", fallbackQuickAdd, appSettings().quickAdd]);

const RESERVED = () => new Map([["meta+KeyQ", copy.quitApp], ["meta+KeyH", copy.hideApp], ["meta+Space", copy.spotlight], ["meta+Tab", copy.switchApps]]);

/** The action that holds `press` now, a macOS-reserved chord included. */
export const holderOf = (press: string, except = ""): string | undefined =>
  RESERVED().get(press)
  ?? CHORD_ROWS.find(row => row.name !== except && row.presses.includes(press))?.what
  ?? LEADER_ROWS.find(row => row.press.toLowerCase() === press.toLowerCase())?.what;

/** The owner of `press` for a lookup: a reserved chord or a row. */
export const ownerOf = (press: string): string | undefined => RESERVED().get(press) ?? CHORD_ROWS.find(row => row.presses.includes(press))?.what;

export const isModifier = (event: KeyboardEvent) => ["Control", "Alt", "Meta", "Shift", "CapsLock"].includes(event.key) || event.isComposing;

/** U5239b: why `event` cannot become the key of action `name`, or the press to save. */
export const checkRecorded = (name: string, event: KeyboardEvent): { press: string } | { refusal: string } => {
  if (!event.metaKey && !event.ctrlKey) return { refusal: copy.shortcutModifier };

  const press = pressOf(event);
  const label = shortcutLabel(press, event.key);
  const holder = holderOf(press, name);

  if (holder) return { refusal: copy.shortcutRefusal(label, holder) };

  if (!appScope().has(press)) return { refusal: copy.shortcutTerminal(label) };

  return { press };
};

/** The saved overrides with `name` moved to `press`, or back to its default for `null`. */
export const shortcutsWith = (name: string, press: string | null): Record<string, string> => {
  const { [name]: _gone, ...rest } = storedSettings().shortcuts;

  return press === null || press === defaultPress(name) ? rest : { ...rest, [name]: press };
};

/** MC41: why a press from `keys.json` cannot be the key of action `name`, or null (U5239b's refusals, without a recorded event). */
export const checkFilePress = (name: string, press: string): string | null => {
  const holder = holderOf(press, name);

  if (holder) return copy.shortcutRefusal(shortcutLabel(press), holder);

  return appScope().has(press) ? null : copy.shortcutTerminal(shortcutLabel(press));
};
