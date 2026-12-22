import { retryRead } from "../app/seam";
import { copy as appCopy } from "./copy";
import type { Emulator, EmulatorFactory, TerminalPreparation } from "./emulator";

type Preparing = { kind: "prepared"; value: TerminalPreparation } | { kind: "stopped"; reason: unknown };

type Deps = {
  createEmulator: EmulatorFactory;
  copy: (id: string, text: string) => Promise<void>;
  adopt: (id: string, emulator: Emulator) => void;
};

export const createPrepare = ({ createEmulator, copy, adopt }: Deps) => async (host: HTMLElement, settled = () => true, signal?: AbortSignal): Promise<TerminalPreparation> => {
  const deadline = AbortSignal.timeout(5_000);
  const cancellation = AbortSignal.any(signal ? [signal, deadline] : [deadline]);
  const asError = (reason: { message: string }): Error => reason instanceof Error ? reason : new Error(reason.message, { cause: reason });
  const stopped = () => ({ kind: "stopped", reason: deadline.aborted ? new Error(appCopy.terminalDestinationUnavailable) : asError(cancellation.reason) }) as const;

  const waiting = new AbortController();

  const gone = new Promise<never>((_, reject) => {
    const abort = () => reject(stopped().reason);

    if (cancellation.aborted) abort();
    else cancellation.addEventListener("abort", abort, { once: true, signal: waiting.signal });
  });

  const attempts = retryRead(async (): Promise<Preparing> => {
    if (cancellation.aborted) return stopped();

    let bound: string | null = null;
    const emulator = createEmulator(crypto.randomUUID(), text => bound ? copy(bound, text) : Promise.resolve());
    let owned = true;
    const dispose = () => { if (owned) { owned = false; emulator.dispose(); } };

    try {
      if (!emulator.prepare) {
        dispose();

        return { kind: "stopped", reason: new Error(appCopy.terminalPreparationUnavailable) };
      }

      const size = await Promise.race([emulator.prepare(host, settled, cancellation), gone]);

      return { kind: "prepared", value: { size, bind: id => {
        if (!owned) return;
        bound = id;
        emulator.bind?.(id);
        adopt(id, emulator);
        owned = false;
      }, dispose } };
    } catch (error) {
      dispose();

      if (cancellation.aborted) return stopped();

      throw error;
    }
  });

  const preparing = await Promise.race([attempts, gone]).catch((error) => {
    void attempts.then(late => { if (late.kind === "prepared") late.value.dispose(); }, () => {});

    throw error;
  }).finally(() => waiting.abort());

  if (preparing.kind === "stopped") throw preparing.reason;

  return preparing.value;
};
