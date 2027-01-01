import { failureDetails, plainFailure } from "../app/refusalCopy";
import PQueue from "p-queue";
import { applying } from "../app/pending";
import type { Applied } from "../app/pending";
import { unknownOutcomeLine } from "../app/failureOf";
import { RpcError } from "../app/seam";
import { coreFailureText } from "../coreFailure";
import type { RailNode } from "@contracts/agent/RailNode";
import { isDoor } from "../state/doorNode";
import type { RailState } from "../state/rail";

const NOT_FOUND = -32001;

export const isNotFound = (error: Error): boolean =>
  error instanceof RpcError && error.code === NOT_FOUND;

export type RailCommand<R> = {
  call: () => Promise<R>;
  draw?: () => () => void;
  item?: string;
  label?: string;
  surface?: "rail" | "pane";
  retry?: () => void;
  retryUnknown?: () => void;
  terminals?: boolean;
  unknown?: (error: Error) => Promise<void>;
};

export const isRegistryUnsaved = (error: Error): boolean => {
  const { message } = error;

  return error instanceof RpcError && message.startsWith("registry_unsaved:");
};

export const showsFailure = (error: Error): boolean =>
  error.name !== "AbortError" && !isNotFound(error);

const applyCommand = async <R>(
  rail: Pick<RailState, "refresh" | "commandFailure">,
  command: RailCommand<R>,
): Promise<Applied<R>> => {
  const lift = command.draw?.();

  try {
    const outcome = await applying(command.call);

    if (outcome.kind === "applied") {
      await rail.refresh(command.terminals ? { terminals: true } : undefined);
      rail.commandFailure.acknowledge(command.item ?? null);
      rail.commandFailure.acknowledgeCore();
    } else if (!(outcome.thrown instanceof Error)) throw outcome.thrown;
    else if (isNotFound(outcome.error)) await rail.refresh();

    return outcome;
  } finally {
    lift?.();
  }
};

const showRefused = <R>(rail: Pick<RailState, "commandFailure">, command: RailCommand<R>, error: Error, unsaved: boolean) => {
  const { message: raw } = error;
  const text = coreFailureText(unsaved ? raw : plainFailure(error));
  const message = command.label === undefined ? text : `${command.label}: ${text}`;

  rail.commandFailure.show(
    message,
    command.item ?? null,
    command.surface ?? "rail",
    command.retry ?? null,
    false,
    unsaved ? null : failureDetails(error),
    unsaved,
  );
};

export const railCommand = async <R>(
  rail: Pick<RailState, "refresh" | "commandFailure">,
  command: RailCommand<R>,
): Promise<Applied<R>> => {
  const outcome = await applyCommand(rail, command);

  if (outcome.kind === "applied" || !showsFailure(outcome.error))
    return outcome;

  const unsaved = isRegistryUnsaved(outcome.error);

  if (outcome.kind === "pending" && !unsaved && command.unknown)
    await command.unknown(outcome.error);
  else if (outcome.kind === "pending" && !unsaved)
    rail.commandFailure.show(unknownOutcomeLine(outcome.error), command.item ?? null, command.surface ?? "rail", command.retryUnknown ?? null, true);
  else showRefused(rail, command, outcome.error, unsaved);

  return outcome;
};

type Launched = RailNode;

type Preparation = NonNullable<
  Awaited<ReturnType<NonNullable<RailState["prepareTerminal"]>>>
>;

export const createLaunch = (rail: RailState) => {
  const sending = new PQueue({ concurrency: 1 });

  return async <T extends Launched>(
    send: (size?: Preparation["size"]) => Promise<T>,
  ): Promise<T> => {
    // SAFETY: no timeout is set, so `add` resolves with the job's result, never `void`.
    const { prepared, reply } = (await sending.add(async () => {
      const prepared = await rail.prepareTerminal?.();

      return { prepared, reply: send(prepared?.size) };
    })) as {
      prepared: Preparation | undefined;
      reply: Promise<T>;
    };

    try {
      const launched = await reply;

      if (isDoor(launched) && launched.terminal_id) prepared?.bind(launched.terminal_id);

      return launched;
    } finally {
      prepared?.dispose();
    }
  };
};
