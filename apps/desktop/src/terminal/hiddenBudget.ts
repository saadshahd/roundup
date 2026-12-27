import { logFailureAs } from "../app/log";
import { copy as appCopy } from "./copy";
import type { Emulator } from "./emulator";

const MIB = 1024 * 1024;

export const HIDDEN_BUDGET_BYTES = Number(import.meta.env.VITE_ROUNDUP_PERF_HIDDEN_BYTES ?? 64 * MIB);

const UNMEASURED_BYTES = 16 * MIB;

export const COMPACT_AFTER_MS = 1_000;

type Kept = { discard: () => void; timer: ReturnType<typeof setTimeout> };

const kept = new Map<Emulator, Kept>();

const measured = new WeakMap<Emulator, number>();

export const leaveHidden = (emulator: Emulator): void => {
  clearTimeout(kept.get(emulator)?.timer);
  kept.delete(emulator);
};

const trim = (): void => {
  let total = 0;

  for (const emulator of kept.keys()) total += measured.get(emulator) ?? 0;

  for (const [emulator, { discard }] of [...kept]) {
    if (total <= HIDDEN_BUDGET_BYTES) return;

    total -= measured.get(emulator) ?? 0;
    leaveHidden(emulator);
    discard();
  }
};

const compact = async (emulator: Emulator): Promise<void> => {
  const bytes = await emulator.compact?.().catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_compact"), UNMEASURED_BYTES));

  measured.set(emulator, bytes ?? UNMEASURED_BYTES);
  trim();
};

export const keepHidden = (emulator: Emulator, discard: () => void): void => {
  leaveHidden(emulator);
  kept.set(emulator, { discard, timer: setTimeout(() => void compact(emulator), COMPACT_AFTER_MS) });
};
