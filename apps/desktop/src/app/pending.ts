import { outcomeOf } from "./seam";

export const SAVE_PAUSE_MS = 500;

export type Applied<T> = { kind: "applied"; value: T } | { kind: "refused"; error: Error; thrown: unknown } | { kind: "pending"; error: Error; thrown: unknown };

export const applying = async <T>(call: () => Promise<T>): Promise<Applied<T>> => {
  try {
    return { kind: "applied", value: await call() };
  } catch (thrown) {
    const error = thrown instanceof Error ? thrown : new Error(String(thrown));

    return { kind: outcomeOf(thrown) === "failed" ? "refused" : "pending", error, thrown };
  }
};

export const applied = async <T>(call: () => Promise<T>): Promise<T> => {
  const result = await applying(call);

  if (result.kind === "applied") return result.value;
  throw result.thrown;
};
