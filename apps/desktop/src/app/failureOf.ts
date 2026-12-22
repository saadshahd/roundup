import type { Event } from "@contracts/Event";
import { copy } from "./copy";
import { INTERNAL_CODE, outcomeOf, RpcError } from "./seam";

const MISSING_CORE = /herdr-core is not installed\..*$/s;

export const failureOf = async <Result>(call: () => Promise<Result>): Promise<string | null> => {
  try {
    await call();

    return null;
  } catch (failure) {
    if (!(failure instanceof Error)) throw failure;

    return failure.message;
  }
};

export const doesClearTodoFailure = (event: Event, id: number): boolean =>
  (event.name === "todo.restored" || event.name === "todo.updated" || event.name === "todo.deleted" || event.name === "todo.commented" || event.name === "todo.refAdded" || event.name === "todo.refRemoved") && event.data.id === id;

export const changeFailureOf = async <Result>(call: () => Promise<Result>): Promise<string | null> => {
  try {
    await call();

    return null;
  } catch (thrown) {
    return outcomeOf(thrown) === "failed" && thrown instanceof Error ? thrown.message : null;
  }
};

export const unknownOutcomeLine = (error: Error): string => {
  if (!(error instanceof RpcError)) return copy.rpcFailure(0);

  const named = error.code === INTERNAL_CODE ? MISSING_CORE.exec(error.message) : null;

  return named === null ? copy.rpcFailure(error.code) : named[0];
};

const INSTALL_COMMAND = /^(herdr-core is not installed\. Install it with: )(curl \S+ \S+ \| sh)$/;

export const missingCoreParts = (message: string): { lead: string; command: string } | null => {
  const found = INSTALL_COMMAND.exec(message);

  const [, lead, command] = found ?? [];

  return lead === undefined || command === undefined ? null : { lead, command };
};
