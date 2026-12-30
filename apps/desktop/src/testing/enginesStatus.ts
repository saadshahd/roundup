import type { EngineRow } from "@contracts/engines/EngineRow";
import type { EngineWait } from "@contracts/engines/EngineWait";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";

export const engineRow = (engine: string, label: string, over: Partial<EngineRow> = {}): EngineRow => ({
  engine, label, plan: "", installed: true, on: true, free: false, limits: [], read_at: null, failed: null, reserved: false, models: [], signed_in: true, install_url: "", ...over,
});

export const outLimit = (resets_at: number): EngineRow["limits"] => [{ label: "5 hours", remaining_pct: 0, resets_at, out: true, known: true, runs_out_at: null }];

export const enginesStatus = (engines: EngineRow[], next: string | null = null, wait: EngineWait | null = null): EnginesStatus => {
  const pick = engines.find(row => row.engine === next);

  return { pick: pick ? { engine: pick.engine, label: pick.label, why: { kind: "first", remaining_pct: 50 }, next: null } : null, wait, engines, read_at: null, sessions: [], counting_since: null };
};
