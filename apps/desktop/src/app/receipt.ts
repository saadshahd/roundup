import { applied } from "./pending";

export const confirmed = async <R>(read: () => Promise<R | null> | null, apply: () => Promise<R>, done: (receipt: R) => boolean) => {
  const asking = read();
  const before = asking && await asking;

  if (before && done(before)) return before;

  try { return await applied(apply); }
  catch (error) {
    const after = await read();

    if (after && done(after)) return after;
    throw error;
  }
};
