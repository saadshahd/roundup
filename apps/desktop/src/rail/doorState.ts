import { doorStatus, hasConversation, isDoor } from "../state/doorNode";
import { copy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import { exitText } from "../ink/exitText";
import type { ExitState } from "../state/rail";

/** Why a Workstream's Door has no running program. `stopped` means launched before and not running now, however it ended. */
export type DoorState =
  | { kind: "starting" }
  | { kind: "failed" }
  | { kind: "unconfirmed" }
  | { kind: "never-started" }
  | { kind: "stopped"; exit: ExitState; reason: string | null; resumes: boolean };

const SIGNAL_PREFIX = "exited by signal: ";

const stopReason = (label: string | undefined): string | null => label?.startsWith(SIGNAL_PREFIX) ? copy.doorStopReason(label.slice(SIGNAL_PREFIX.length)) : null;

/** `null` while the Door's program runs; `exit` is `rail.exitOf` for the Workstream, `pending` and `failed` are the Rail's record of a `rail.startDoor` call. */
export const doorStateOf = (workstream: RailNode, exit: ExitState | null, pending: boolean, failed: boolean, unconfirmed = false): DoorState | null => {
  if (exit === null) return null;

  if (pending) return { kind: "starting" };

  if (unconfirmed) return { kind: "unconfirmed" };

  if (failed) return { kind: "failed" };

  return !isDoor(workstream) || workstream.attempt === null ? { kind: "never-started" } : { kind: "stopped", exit, reason: stopReason(doorStatus(workstream)?.label), resumes: hasConversation(workstream) };
};

export const doorStateText = (state: DoorState, name: string): string => {
  switch (state.kind) {
    case "starting":
      return copy.startingDoor(name);
    case "unconfirmed":
      return copy.doorUnconfirmed;
    case "failed":
      return copy.doorDidNotStart;
    case "never-started":
      return copy.doorNotStarted;
    case "stopped":
      if (state.reason !== null) return copy.doorStoppedBecause(name, state.reason);

      return state.exit.kind === "unknown" ? copy.doorStopped(name) : copy.doorStoppedWithExit(name, exitText(state.exit));
  }
};

export const doorStateLine = (state: DoorState, empty: string): string => state.kind !== "stopped" ? empty : state.resumes ? copy.doorStartResumes : copy.doorStartFresh;
