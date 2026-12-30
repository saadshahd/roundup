import type { RailNode } from "@contracts/agent/RailNode";
import type { AppSeam } from "../../app/seam";
import { choicesFor, choiceText, createEngineStatus, engineOf } from "../../state/continueOn";
import { isDoor } from "../../state/doorNode";
import type { RailState } from "../../state/rail";
import { isMode } from "../layout";
import { continueCall } from "./continueCall";
import type { Candidate } from "./entries";
import type { createModeRestart } from "./modeRestart";

export const createEngineEntries = (deps: { app: AppSeam; rail: RailState }, restartMode: ReturnType<typeof createModeRestart>["restartMode"]) => {
  const engines = createEngineStatus(deps.app, true);

  return (node: RailNode, reported: (run: () => Promise<void>) => () => Promise<void>): Candidate[] => {
    void engines.refresh();

    if (!isDoor(node)) return [];

    const reports = node.kind === "agent" && !isMode(node);

    return choicesFor(engines.status(), engineOf(node)).map(choice => {
      const run = continueCall(deps.app, deps.rail, restartMode, node, choice.engine);

      return { id: `continue-on:engine:${choice.engine}`, label: choiceText(choice), enabled: !choice.out, listed: true, run: reports ? reported(run) : run };
    });
  };
};
