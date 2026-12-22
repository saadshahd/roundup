import { createEffect, createMemo, onCleanup } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import type { ConnectedProject } from "../state/connectedProject";
import { CHORDS } from "./chords";
import { armLeader, endLeader, leaderArmed, modalOpen, registerKeys } from "./registry";

export const createLeader = ({ daemonExit }: Pick<ConnectedProject, "daemonExit">) => {
  registerKeys({ kind: "app" }, [{
    action: CHORDS["leader.open"],
    searchable: false,
    capture: () => ({ available: () => daemonExit() === null && document.querySelector(".spawn-prompt-field") === null, invoke: () => armLeader() }),
  }]);

  createEffect(createMemo(() => leaderArmed() && modalOpen()), interrupted => { if (interrupted) endLeader(); });

  const pointer = (event: PointerEvent) => {
    if (event.target instanceof Element && event.target.closest(".hint-line.leader button[data-hint]:not(:disabled)")) return;
    endLeader();
  };

  makeEventListener(window, "pointerdown", pointer, true);
  onCleanup(endLeader);
};
