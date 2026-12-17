import { makeEventListener } from "@solid-primitives/event-listener";
import { copy } from "./copy";
import type { RailState } from "../state/rail";

export const clearFailureOnClick = (rail: Pick<RailState, "commandFailure" | "clearWorkstreamFailure" | "clearStorageFailure">) => {
  const failure = rail.commandFailure;

  makeEventListener(document, "click", (event: MouseEvent) => {
    const recoversSpawn = failure.message()?.startsWith(`${copy.newAgent}: `);
    const usesRecovery = event.target instanceof Element && event.target.closest(".rail-command-notice, .rail-actions");

    if (!failure.retry() || recoversSpawn && !usesRecovery) {
      failure.clear();
      rail.clearWorkstreamFailure();
    }

    rail.clearStorageFailure();
  }, { capture: true });
};
