import type { RailNode } from "@contracts/agent/RailNode";
import { isSnoozed } from "./attention";
import { copy } from "./copy";

const HOUR = 3_600_000;

const NINE = 9;

const atNine = (from: Date, days: number) => new Date(from.getFullYear(), from.getMonth(), from.getDate() + days, NINE).getTime();

/** NSZ1: the three presets, in local time: three hours on, the next 09:00, and the 09:00 of the coming Monday. */
export const snoozePresets = (now: number): { label: string; until: number }[] => {
  const from = new Date(now);
  const tomorrow = atNine(from, 1);
  const toMonday = (8 - from.getDay()) % 7 || 7;

  return [
    { label: copy.snoozeInThreeHours, until: now + 3 * HOUR },
    { label: copy.snoozeTomorrow, until: tomorrow },
    { label: copy.snoozeNextMonday, until: atNine(from, toMonday) },
  ];
};

const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false });

const day = new Intl.DateTimeFormat("en-GB", { weekday: "short" });

/** NSZ4a: `14:30` within the day, else `Tue 09:00`. */
export const snoozedUntilText = (until: number, now: number): string =>
  until - now < 24 * HOUR && new Date(until).getDate() === new Date(now).getDate() ? clock.format(until) : `${day.format(until)} ${clock.format(until)}`;

/** NSZ1: the value a `datetime-local` field reads for a time, in local time. */
export const localInput = (at: number): string => {
  const date = new Date(at - new Date(at).getTimezoneOffset() * 60_000);

  return date.toISOString().slice(0, 16);
};

/** NSZ1: the time a `datetime-local` value names, or `null` when it names none or is not after `now`. */
export const typedUntil = (value: string, now: number): number | null => {
  const at = new Date(value).getTime();

  return Number.isFinite(at) && at > now ? at : null;
};

/** NSZ2d: whether the row's control reads `Unsnooze`; NSZ3: the one rule is `isSnoozed`. */
export const snoozedUntilOf = (node: RailNode, now: number): number | null => isSnoozed(node, now) && node.kind === "agent" ? node.snoozed_until ?? null : null;

/** NSZ1: an Agent whose ask the user may snooze now, or unsnooze: Kind `needs-you` and not waiting on another Agent. */
export const snoozable = (node: RailNode): boolean => node.kind === "agent" && node.status?.kind === "needs-you";
