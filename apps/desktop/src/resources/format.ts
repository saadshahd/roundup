import { copy } from "./copy";

export const MISSING = copy.missing;

const UNITS = [copy.kilobyteUnit, copy.megabyteUnit, copy.gigabyteUnit, copy.terabyteUnit] as const;

const usable = (value: number | null | undefined): value is number => value !== null && value !== undefined && Number.isFinite(value) && value >= 0;

const halfUp = (value: number): number => Math.floor(value + 0.5);

export const sizeText = (bytes: number | null | undefined): string => {
  if (!usable(bytes)) return MISSING;

  if (bytes < 1000) return copy.bytes(halfUp(bytes));

  let unit = 0;
  let value = bytes / 1000;

  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }

  let rounded = halfUp(value * 10) / 10;

  if (rounded >= 100) rounded = halfUp(value);

  if (rounded >= 1000 && unit < UNITS.length - 1) {
    unit += 1;
    rounded = halfUp((value / 1000) * 10) / 10;
  }

  return copy.counted(rounded >= 100 ? rounded : rounded.toFixed(1), UNITS[unit]!);
};

export const cpuText = (percent: number | null | undefined): string => (usable(percent) ? copy.percent(halfUp(percent)) : MISSING);
