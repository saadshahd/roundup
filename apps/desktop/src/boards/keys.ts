import { isTextEntry } from "../keys/focus";
import type { SurfaceMount } from "./surface";

type BoardKeys = {
  surface(): SurfaceMount | undefined;
  acting(): boolean;
  shut(): void;
  refocus(): void;
};

const onMac = () => /Mac/.test(navigator.platform);

const plain = (event: KeyboardEvent) => !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey;

const escapeKey = (deps: BoardKeys, event: KeyboardEvent) => {
  const surface = deps.surface();

  if (event.repeat || deps.acting() || !surface) return;

  const outcome = surface.escape();

  if (outcome === "native") {
    deps.refocus();

    return;
  }

  event.preventDefault();
  event.stopPropagation();

  if (outcome === "empty") deps.shut();
};

const controlZ = (event: KeyboardEvent, target: Element) => {
  if (event.code !== "KeyZ" || !event.ctrlKey || event.metaKey || event.altKey || !onMac() || isTextEntry(target)) return;

  event.preventDefault();
  event.stopPropagation();
  target.dispatchEvent(new KeyboardEvent("keydown", { key: event.key, code: event.code, shiftKey: event.shiftKey, metaKey: true, bubbles: true, cancelable: true }));
};

export const boardKeydown = (deps: BoardKeys) => (event: KeyboardEvent) => {
  const target = event.target;

  if (!(target instanceof Element) || target.closest(".note-editor")) return;

  if (event.key === "Escape" && plain(event) && !event.isComposing) escapeKey(deps, event);
  else controlZ(event, target);
};

type Shortcuts = {
  session(): { polished(): boolean; undoPolish(): Promise<void>; notes: { open(ids: string[]): void } };
  selection(): readonly string[];
};

export const boardShortcuts = (deps: Shortcuts) => (event: KeyboardEvent) => {
  if (event.key === "z" && (event.metaKey || event.ctrlKey) && !event.shiftKey && deps.session().polished()) {
    event.preventDefault();
    void deps.session().undoPolish();

    return;
  }

  const target = event.target;
  const typing = target instanceof HTMLElement && target.closest("input, textarea, [contenteditable]") !== null;

  if (event.key.toLowerCase() === "n" && !event.metaKey && !event.ctrlKey && !event.altKey && !typing && deps.selection().length > 0) {
    event.preventDefault();
    deps.session().notes.open([...deps.selection()]);
  }
};
