import { makeEventListener } from "@solid-primitives/event-listener";
import { createRoot, getOwner, runWithOwner } from "solid-js";
import { logFailure } from "../app/log";
import { captureFocus } from "../keys/focus";
import { clipboardFailure, plainMessage, readPaste } from "../app/clipboard";
import { copy as appCopy } from "./copy";
import type { ConnectedProject } from "../state/connectedProject";
import type { Emulator } from "./emulator";
import type { Failures } from "./failures";

export type Clipboard = {
  copy(id: string, text?: string): Promise<void>;
  program(id: string, text: string): Promise<void>;
  paste(id: string, event: Pick<ClipboardEvent, "clipboardData">): Promise<void>;
  pastePaths(id: string, paths: string[]): void;
  pasteDropped(id: string, paths: string[]): void;
  listen(id: string, host: HTMLElement): () => void;
};

type Deps = {
  connected: ConnectedProject;
  failures: Failures;
  emulatorFor: (id: string) => Emulator;
  exited: (id: string) => boolean;
  isFocused: (id: string) => boolean;
};

export const createClipboard = ({ connected, failures, emulatorFor, exited, isFocused }: Deps): Clipboard => {
  const { app, daemonExit } = connected;
  // A Terminal shows from an effect's apply, which has no owner of its own: its listeners belong to this Clipboard's.
  const owner = getOwner();

  const copy: Clipboard["copy"] = async (id, text) => {
    const selection = text ?? emulatorFor(id).selection();

    if (!selection && text === undefined) return;

    try {
      await app.writeClipboardText(selection);
      failures.set(id, "clipboard", null);
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      failures.set(id, "clipboard", clipboardFailure("copy", thrown), { started: true });
    }
  };

  const program: Clipboard["program"] = async (_id, text) => {
    if (text === "") return;

    try {
      await app.writeClipboardText(text);
    } catch (thrown) {
      logFailure(appCopy.clipboardWriteLog, thrown);
    }
  };

  const pastePaths: Clipboard["pastePaths"] = (id, paths) => {
    if (!isFocused(id) || paths.length === 0 || exited(id) || daemonExit() !== null) return;

    emulatorFor(id).paste(`${paths.map((path) => `'${path.replaceAll("'", "'\\''")}'`).join(" ")} `);
  };

  const imagePath = /\.(png|jpe?g|gif|webp)$/i;

  const pasteDropped: Clipboard["pasteDropped"] = (id, paths) => {
    if (!paths.some((path) => imagePath.test(path))) {
      pastePaths(id, paths);

      return;
    }

    if (exited(id) || daemonExit() !== null) return;

    // The temporary file can vanish once the drag ends, so every copy starts inside the drop handler.
    const copies = paths.map((path) => (imagePath.test(path) ? app.saveDroppedImage(path) : Promise.resolve(path)));

    void Promise.allSettled(copies).then((settled) => {
      const rejected = settled.find((result) => result.status === "rejected");
      const reason: unknown = rejected?.reason;

      if (reason !== undefined && !(reason instanceof Error)) throw reason;

      if (reason instanceof Error) failures.set(id, "clipboard", clipboardFailure("drop", reason), { started: true });
      else failures.set(id, "clipboard", null);
      pastePaths(id, settled.flatMap((result) => (result.status === "fulfilled" ? [result.value] : [])));
    });
  };

  const paste: Clipboard["paste"] = async (id, event) => {
    if (!isFocused(id) || exited(id) || daemonExit() !== null) return;

    const focus = captureFocus();
    const signal = focus.signal();

    const check = () => {
      if (signal.aborted || !isFocused(id)) throw new Error(appCopy.terminalFocusChanged, { cause: plainMessage });
    };

    try {
      const pasted = await readPaste(event);
      check();

      if (pasted.kind === "image") {
        const path = await app.savePastedImage(pasted.image);

        check();
        pastePaths(id, [path]);
      } else if (pasted.kind === "text" && !exited(id) && daemonExit() === null) emulatorFor(id).paste(pasted.text);

      failures.set(id, "clipboard", null);
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      failures.set(id, "clipboard", clipboardFailure("paste", thrown), { started: true });
    } finally {
      // Release the pending focus request without moving focus after the paste settles.
      focus(() => {});
    }
  };

  const listen: Clipboard["listen"] = (id, host) => {
    const editor = (target: EventTarget | null) => target instanceof Element
      && !!target.closest('input, textarea, [contenteditable="true"]') && !target.closest(".xterm-helper-textarea");

    const onPaste = (event: ClipboardEvent) => {
      if (editor(event.target) || !isFocused(id)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void paste(id, event);
    };

    const onKey = (event: KeyboardEvent) => {
      if (editor(event.target) || !event.metaKey) return;

      if (event.key.toLowerCase() === "v" && (event.ctrlKey || event.altKey || event.shiftKey)) {
        event.preventDefault();
        event.stopImmediatePropagation();

        return;
      }

      if (event.ctrlKey || event.altKey || event.shiftKey || event.key.toLowerCase() !== "c") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void copy(id);
    };

    // The standard Edit > Copy reaches the webview as a `copy` event, not a key press; a key press that did arrive was consumed by onKey, so exactly one runs.
    const onCopy = (event: ClipboardEvent) => {
      if (editor(event.target) || !emulatorFor(id).selection()) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void copy(id);
    };

    return runWithOwner(owner, () => createRoot(dispose => {
      makeEventListener(host, "paste", onPaste, true);
      makeEventListener(host, "copy", onCopy, true);
      makeEventListener(host, "keydown", onKey, true);

      return dispose;
    }));
  };

  return { copy, program, paste, pastePaths, pasteDropped, listen };
};
