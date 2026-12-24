import type { BoardElement } from "./excalidraw";

export type LeftToEnd = {
  activeTool?: { type?: string };
  editingTextElement?: unknown;
  newElement?: unknown;
  multiElement?: unknown;
  editingLinearElement?: unknown;
  croppingElementId?: unknown;
  editingGroupId?: unknown;
  openMenu?: unknown;
  openPopup?: unknown;
  openDialog?: unknown;
  openSidebar?: unknown;
  contextMenu?: unknown;
  selectedElementIds?: Record<string, boolean>;
};

export type EscapeOutcome = "native" | "handled" | "empty";

const NATIVE_ESCAPE = ["editingTextElement", "newElement", "multiElement", "editingLinearElement", "croppingElementId", "editingGroupId", "openMenu", "openPopup", "openDialog", "contextMenu"] as const;

const escapeOutcome = (state: LeftToEnd): "native" | "sidebar" | "selection" | "empty" => {
  if ((state.activeTool?.type ?? "selection") !== "selection" || NATIVE_ESCAPE.some(key => Boolean(state[key]))) return "native";

  if (state.openSidebar) return "sidebar";

  return Object.values(state.selectedElementIds ?? {}).some(Boolean) ? "selection" : "empty";
};

const frame = (): Promise<void> => new Promise(resolve => {
  const fallback = setTimeout(resolve, 50);

  requestAnimationFrame(() => {
    clearTimeout(fallback);
    resolve();
  });
});

export const once = (run: () => void) => {
  let done = false;

  return () => {
    if (done) return;

    done = true;
    run();
  };
};

type Handle = {
  getAppState(): LeftToEnd;
  toggleSidebar(options: { name: string; force: boolean }): boolean;
  updateScene(scene: { elements?: readonly BoardElement[]; appState?: { selectedElementIds: Record<string, boolean> }; captureUpdate?: "NEVER" }): void;
};

export const canvasControls = (host: HTMLElement, handle: () => Handle | undefined, flush: () => void) => {
  const canvasElement = () => host.querySelector<HTMLElement>(".excalidraw-container, [data-excalidraw-canvas]");

  return {
    focus: () => canvasElement()?.focus({ preventScroll: true }),
    escape: (): EscapeOutcome => {
      const api = handle();
      const left = api ? escapeOutcome(api.getAppState()) : "empty";

      if (left === "native") return "native";

      if (left === "sidebar") api?.toggleSidebar({ name: "default", force: false });
      else if (left === "selection") api?.updateScene({ appState: { selectedElementIds: {} }, captureUpdate: "NEVER" });
      else return "empty";

      return "handled";
    },
    settle: async () => {
      const state = handle()?.getAppState();
      const active = host.ownerDocument.activeElement;
      let finishing = false;

      if (state?.editingTextElement && active instanceof HTMLElement && host.contains(active)) {
        active.blur();
        finishing = true;
      }

      if (state?.newElement || state?.multiElement || state?.editingLinearElement) {
        (canvasElement() ?? host).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true }));
        finishing = true;
      }

      if (finishing) await frame();

      flush();
    },
  };
};
