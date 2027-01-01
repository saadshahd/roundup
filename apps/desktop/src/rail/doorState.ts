import { doorStatus, hasConversation, isAsleep, isDoor } from "../state/doorNode";
import { copy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import { exitText } from "../ink/exitText";
import type { ExitState } from "../state/rail";

export type DoorState =
  | { kind: "starting" }
  | { kind: "failed" }
  | { kind: "unconfirmed" }
  | { kind: "never-started" }
  | { kind: "stopped"; exit: ExitState; reason: string | null; resumes: boolean };

const stopReason = (label: string | undefined): string | null => label === undefined ? null : copy.doorStopReason(label);

export const doorStateOf = (workstream: RailNode, exit: ExitState | null, pending: boolean, failed: boolean, unconfirmed = false): DoorState | null => {
  if (exit === null || isAsleep(workstream)) return null;

  if (pending) return { kind: "starting" };

  if (unconfirmed) return { kind: "unconfirmed" };

  if (failed) return { kind: "failed" };

  return !isDoor(workstream) || workstream.attempt === null ? { kind: "never-started" } : { kind: "stopped", exit, reason: stopReason(doorStatus(workstream)?.label) ?? (exit.kind === "code" && exit.code !== 0 ? copy.doorCrashed : null), resumes: hasConversation(workstream) };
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
