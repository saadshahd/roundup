import { captureFocus, focusTarget } from "../keys/focus";
import type { Place } from "./places";
import type { Screens } from "../terminal/screens";

export const focusPane = (): void => {
  const target = focusTarget("pane.terminal");
  target?.focus();

  if (document.activeElement !== target) focusTarget("terminal.new")?.focus();
};

export const bubbleElement = (id: string): HTMLElement | null => document.querySelector<HTMLElement>(`[data-bubble="${id}"]`);

export const focusItem = (id: string, place: Place | undefined, screens: Screens): void => {
  if (place?.min) document.querySelector<HTMLElement>(`.terminal-tab[data-bubble="${id}"]`)?.focus();
  else screens.emulatorFor(id).focus();
};

export const focusedId = (active: Element | null = document.activeElement): string | null => {
  return active instanceof Element ? (active.closest<HTMLElement>("[data-bubble]")?.dataset.bubble ?? null) : null;
};

export const closeFocused = (focus: Element | null, back: Element | null, close: (id: string) => Promise<boolean>): void => {
  const id = focusedId(focus);

  if (id === null) return;

  const focusReturn = captureFocus();
  const fromTab = focus?.closest(".terminal-tabs") !== null;

  void close(id).then(removed => {
    if (!removed || fromTab) return;

    focusReturn(() => {
      if (back instanceof HTMLElement && back.isConnected) back.focus();
      else focusPane();
    });
  });
};

export const onBubbleFocus = (event: FocusEvent, remember: (id: string) => void): void => {
  if (!(event.target instanceof Element)) return;

  const id = event.target.closest<HTMLElement>("[data-bubble]")?.dataset.bubble;

  if (id !== undefined) {
    remember(id);
    document.querySelector<HTMLElement>(`.terminal-tab-pair[data-bubble="${id}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
};

export const hasTerminalFocus = (focus: Element | null): boolean => focus?.isConnected === true && focus.closest(".bubble, button.terminal-tab, .pane-screen") !== null;
