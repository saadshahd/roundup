import { plainFailure } from "../app/refusalCopy";
import { captureFocus, focusTarget } from "../keys/focus";
import { flush, onCleanup, createSignal, type Accessor } from "solid-js";
import { createMessageToast } from "../ink/messageToast";
import { outcomeOf } from "../app/seam";
import { copy } from "./copy";
import { askOnce } from "../settings/warnings";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { ConnectedProject } from "../state/connectedProject";

export const createTerminalClose = (connected: ConnectedProject, shown: Accessor<readonly TerminalInfo[]>, nameFor: (terminal: TerminalInfo) => string, setFailure: (message: string | null, terminal?: TerminalInfo) => void, clearItemFailure: (terminal: TerminalInfo) => void, failureRecord: () => { message: string } | null) => {
  const { app, rail } = connected;
  const [closing, setClosing] = createSignal<ReadonlySet<string>>(new Set());
  const [retry, setRetry] = createSignal<{ id: string; message: string } | null>(null);

  let mounted = true;
  let transfer: (() => void) | undefined;
  onCleanup(() => { mounted = false; transfer?.(); });

  // The connection already owns App/Rail recovery; removed Bubble owners hand their failure to it.
  const reportFailure = (error: Error, action: string, terminal: TerminalInfo | undefined, recover: () => void) => {
    const message = `${action}: ${outcomeOf(error) === "unknown" ? copy.terminalOutcomeUnknown : ""}${plainFailure(error)}`;

    const publish = () => {
      if (terminal) rail.commandFailure.showTerminal(message, terminal, "rail", recover);
      else rail.commandFailure.show(message, null, "rail", recover);
    };

    if (!mounted) publish();
    else {
      setFailure(plainFailure(error), terminal);
      flush();
      const original = failureRecord();
      transfer = () => { if (failureRecord() === original) publish(); };
    }
  };

  const close = async (id: string, captured = shown().find(terminal => terminal.id === id)): Promise<void> => {
    if (closing().has(id)) return;

    const terminal = captured;
    const focus = captureFocus();
    const active = document.activeElement;
    const controlHadFocus = active instanceof Element && active.closest("[data-bubble]")?.getAttribute("data-bubble") === id;
    setClosing((ids) => new Set([...ids, id]));

    try {
      if (!terminal || connected.daemonExit() !== null) return;

      if (!rail.terminals().some(item => item.id === terminal.id && item.incarnation === terminal.incarnation)) return;
      const accepted = !terminal.running || await askOnce(app, "close-terminal", { title: copy.closeQuestion(nameFor(terminal)), message: copy.closeTerminalWarning, okLabel: copy.close, cancelLabel: copy.keep });

      if (!accepted) {
        focus(() => { if (active instanceof HTMLElement && active.isConnected) active.focus({ preventScroll: true }); });

        return;
      }

      if (!rail.terminals().some(item => item.id === terminal.id && item.incarnation === terminal.incarnation)) return;
      await app.rpc("terminal.close", { id });
      await rail.refresh({ terminals: true });
      setRetry((prior) => prior?.id === id ? null : prior);
      clearItemFailure(terminal);

      if (mounted && controlHadFocus) queueMicrotask(() => focus(() => {
        const remaining = shown();
        const nextId = remaining.find((terminal) => Number(terminal.id) > Number(id))?.id ?? remaining.at(-1)?.id;
        const control = nextId === undefined ? focusTarget("terminal.new") : document.querySelector<HTMLElement>(`.terminal-tab[data-bubble="${nextId}"]`);
        control?.focus();
      }));
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      setRetry({ id, message: plainFailure(thrown) });
      reportFailure(thrown, `${copy.close} ${terminal ? nameFor(terminal) : id}`, terminal, () => { void close(id, terminal); });
    } finally {
      setClosing((ids) => new Set([...ids].filter((prior) => prior !== id)));
    }
  };

  const toastFailure = (line: { message: () => string | null; dismiss: () => void; again: () => (() => void | Promise<void>) | undefined }) => createMessageToast({
    started: true,
    get message() { return line.message(); },
    dismiss: line.dismiss,
    get recover() {
      const failed = retry()?.message === line.message();
      const again = line.again();

      // Retry starts from the original close control, so cancel and success keep their normal focus destinations.
      if (failed) {
        return { run: () => {
          const id = retry()?.id;

          if (id === undefined) return;

          focusTarget(`bubble.${id}.close`)?.focus();

          return void close(id);
        } };
      }

      return again ? { run: again } : undefined;
    },
  });

  return { close, closing, toastFailure, reportFailure, mounted: () => mounted };
};
