import { plainFailure } from "../app/refusalCopy";
import { createSignal, type Accessor } from "solid-js";

export type FailureKind = "source-mapping";

export type Failure = {
  message: Accessor<string | null>;
  kind: Accessor<FailureKind | undefined>;
  clear(): void;
  show(message: string, kind?: FailureKind): void;
  run(work: () => Promise<void>): Promise<void>;
};

export const createFailure = (): Failure => {
  const [shown, setShown] = createSignal<{ message: string; kind?: FailureKind | undefined } | null>(null, { ownedWrite: true });

  return {
    message: () => shown()?.message ?? null,
    kind: () => shown()?.kind,
    clear: () => setShown(null),
    show: (message, kind) => setShown({ message, kind }),
    run: async (work) => {
      setShown(null);

      try {
        await work();
      } catch (thrown) {
        if (!(thrown instanceof Error)) throw thrown;

        setShown({ message: plainFailure(thrown) });
      }
    },
  };
};
