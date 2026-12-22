import { createMemo, createSignal, type Accessor } from "solid-js";
import { createItemFailures } from "../ink/itemFailures";

export type BubbleTerminal = { id: string; incarnation: string };

export type BubbleFailure = { message: string; terminal: BubbleTerminal | null };

const keyOf = (terminal: BubbleTerminal): string => `${terminal.id}:${terminal.incarnation}`;

/**
 * P3557c: the one failure the Bubbles show. A Terminal's is keyed `${id}:${incarnation}` and leaves with it,
 * except while the Daemon has exited (`present` answers `"unknown"`); one with no Terminal stays until dismissed.
 */
export const createBubbleFailure = (present: Accessor<readonly BubbleTerminal[] | "unknown">) => {
  const failures = createItemFailures<string>(() => {
    const terminals = present();

    return terminals === "unknown" ? terminals : terminals.map(keyOf);
  });

  const [general, setGeneral] = createSignal<string | null>(null);
  const [failed, setFailed] = createSignal<BubbleTerminal | null>(null);

  // One object per failure: close.tsx hands a failure over by identity.
  const failure = createMemo((): BubbleFailure | null => {
    const message = general();

    if (message !== null) return { message, terminal: null };
    const terminal = failed();
    const cause = terminal === null ? undefined : failures.failure(keyOf(terminal));

    return terminal === null || cause === undefined ? null : { message: cause, terminal };
  });

  const set = (value: BubbleFailure | null): void => {
    const prior = failed();

    if (prior !== null) failures.clear(keyOf(prior));
    setGeneral(value !== null && value.terminal === null ? value.message : null);
    setFailed(value?.terminal ?? null);

    if (value?.terminal) failures.fail(keyOf(value.terminal), value.message);
  };

  return { failure, set, clearGeneral: (): void => { setGeneral(null); }, clearTerminal: (terminal: BubbleTerminal): void => failures.clear(keyOf(terminal)) };
};
