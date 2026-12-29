import { createSignal } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { EngineRow } from "@contracts/engines/EngineRow";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { AppSeam } from "../app/seam";
import { clockTime, copy } from "../sharedCopy";
import { isDoor } from "./doorNode";

const CLAUDE_CODE = "claude-code";

export type EngineChoice = { engine: string; label: string; next: boolean; out: boolean; back: number | null };

export const engineOf = (node: RailNode) => isDoor(node) ? node.engine ?? CLAUDE_CODE : CLAUDE_CODE;

const backOf = (row: EngineRow): number | null => {
  const out = row.limits.filter(limit => limit.out);

  return out.length === 0 ? null : Math.max(0, ...out.map(limit => limit.resets_at));
};

export const isOut = (row: EngineRow | undefined) => row !== undefined && row.limits.some(limit => limit.out);

export const rowOf = (status: EnginesStatus | null, engine: string) => status?.engines.find(row => row.engine === engine);

export const whenText = (at: number, now = Date.now()) => {
  const date = new Date(at * 1000);
  const time = clockTime.format(date);

  return date.toDateString() === new Date(now).toDateString() ? time : `${date.toLocaleDateString("en-GB", { weekday: "short" })} ${time}`;
};

export const choicesFor = (status: EnginesStatus | null, current: string): EngineChoice[] =>
  (status?.engines ?? []).filter(row => row.on && row.installed && row.engine !== current).map(row => {
    const out = isOut(row);

    return { engine: row.engine, label: row.label, out, back: backOf(row), next: !out && status?.pick?.engine === row.engine };
  });

export const choiceText = (choice: EngineChoice) =>
  choice.out ? `${choice.label} · ${choice.back === null || choice.back === 0 ? copy.engineOut : copy.engineOutUntil(whenText(choice.back))}` : choice.next ? `${choice.label} · ${copy.engineNext}` : choice.label;

export const createEngineStatus = (app: Pick<AppSeam, "rpc">, now = false) => {
  const [status, setStatus] = createSignal<EnginesStatus | null>(null);

  const refresh = async () => {
    const read = await app.rpc("engines.status", null).catch(() => null);

    if (read !== null) setStatus(read);
  };

  if (now) void refresh();

  return { status, refresh };
};
