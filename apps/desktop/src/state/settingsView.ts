import { captureFocus, queueFocus } from "../keys/focus";
import { createSignal, untrack, type Accessor } from "solid-js";

export type SettingsViewState = {
  open: Accessor<boolean>;
  page: Accessor<"import-work">;
  show(opener: HTMLElement, page?: "import-work", restore?: () => void): void;
  close(refocus?: boolean): void;
};

export const createSettingsView = (): SettingsViewState => {
  const [open, setOpen] = createSignal(false);
  const [page, setPage] = createSignal<"import-work">("import-work");
  let restore: (() => void) | undefined;
  let opener: HTMLElement | undefined;

  return {
    open, page,
    show: (from, next = "import-work", returning) => {
      captureFocus(true);

      if (!untrack(open)) { opener = from; restore = returning; }

      setPage(next); setOpen(true);
    },
    close: (refocus = true) => {
      setOpen(false);

      if (refocus) {
        restore?.();

        const focus = () => {
          const target = opener?.isConnected ? opener : document.querySelector<HTMLElement>(".rail .rail-row");
          target?.focus();
        };

        focus();
        queueFocus(() => { if (document.activeElement === document.body) focus(); });
      }
    },
  };
};
