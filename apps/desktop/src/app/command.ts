import { plainFailure } from "./refusalCopy";
import { createSignal, type Accessor } from "solid-js";
import { applying } from "./pending";

export type CommandState = { kind: "idle" } | { kind: "pending" } | { kind: "failed"; message: string };

export type Ran<T> =
  | { kind: "applied"; value: T }
  | { kind: "failed"; error: Error; outcome: "failed" | "unknown" }
  | { kind: "aborted"; error: Error };

export type Command<A extends unknown[], T> = ((...args: A) => Promise<Ran<T>>) & { state: Accessor<CommandState> };

export type CommandOptions = {
  fail?: (message: string, error: Error) => void;
  rethrow?: boolean;
};

export const command = <A extends unknown[], T>(run: (...args: A) => Promise<T>, { fail, rethrow = false }: CommandOptions = {}): Command<A, T> => {
  const [state, setState] = createSignal<CommandState>({ kind: "idle" }, { ownedWrite: true });
  let inflight = 0;

  const call = async (...args: A): Promise<Ran<T>> => {
    inflight++;
    setState({ kind: "pending" });

    try {
      const result = await applying(() => run(...args));

      if (result.kind === "applied") {
        setState({ kind: "idle" });

        return result;
      }

      if (!(result.thrown instanceof Error)) throw result.thrown;

      if (result.thrown.name === "AbortError") {
        setState({ kind: "idle" });

        return { kind: "aborted", error: result.error };
      }

      setState({ kind: "failed", message: plainFailure(result.error) });
      fail?.(plainFailure(result.error), result.error);

      if (rethrow) throw result.thrown;

      return { kind: "failed", error: result.error, outcome: result.kind === "refused" ? "failed" : "unknown" };
    } finally {
      inflight--;

      if (inflight > 0) setState({ kind: "pending" });
    }
  };

  return Object.assign(call, { state });
};
