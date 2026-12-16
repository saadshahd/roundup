import type { RailNode } from "@contracts/agent/RailNode";
import { isSnoozed } from "./attention";
import { copy } from "./copy";

const HOUR = 3_600_000;

const NINE = 9;

const atNine = (from: Date, days: number) => new Date(from.getFullYear(), from.getMonth(), from.getDate() + days, NINE).getTime();

export const snoozePresets = (now: number): { label: string; until: number }[] => {
  const from = new Date(now);
  const tomorrow = atNine(from, 1);
  const toMonday = (8 - from.getDay()) % 7 || 7;

  return [
    { label: copy.snoozeInThreeHours, until: now + 3 * HOUR },
    { label: copy.snoozeTomorrow, until: tomorrow },
    { label: copy.snoozeNextMonday("09:00"), until: atNine(from, toMonday) },
  ];
};

const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false });

const day = new Intl.DateTimeFormat("en-GB", { weekday: "short" });

export const snoozedUntilText = (until: number, now: number): string =>
  until - now < 24 * HOUR && new Date(until).getDate() === new Date(now).getDate() ? clock.format(until) : `${day.format(until)} ${clock.format(until)}`;

export const localInput = (at: number): string => {
  const date = new Date(at - new Date(at).getTimezoneOffset() * 60_000);

  return date.toISOString().slice(0, 16);
};

export const typedUntil = (value: string, now: number): number | null => {
  const at = new Date(value).getTime();

  return Number.isFinite(at) && at > now ? at : null;
};

export const snoozedUntilOf = (node: RailNode, now: number): number | null => isSnoozed(node, now) && node.kind === "agent" ? node.snoozed_until ?? null : null;

export const snoozable = (node: RailNode): boolean => node.kind === "agent" && node.status?.kind === "needs-you";

export const snoozeItem = (snoozer: { available: (id: string) => boolean; open: (id: string) => void; unsnooze: (id: string) => Promise<void> }, node: RailNode) => {
  const snoozed = snoozedUntilOf(node, Date.now()) !== null;

  return { when: snoozer.available(node.id), id: snoozed ? "unsnooze" : "snooze", label: snoozed ? copy.unsnooze : copy.snooze, run: () => { if (snoozed) void snoozer.unsnooze(node.id); else snoozer.open(node.id); } };
};
