import { Show, onSettled } from "solid-js";
import { plainFailure } from "../app/refusalCopy";
import type { RailNode } from "@contracts/agent/RailNode";
import { BusyButton } from "../ui/BusyButton";
import { continueCall } from "../rail/menu/continueCall";
import { createModeRestart } from "../rail/menu/modeRestart";
import { createEngineStatus, engineOf, isOut, rowOf, whenText } from "../state/continueOn";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";

export const QuotaStop = (props: { node: RailNode }) => {
  const { app, rail } = useConnectedProject();
  const { status, refresh } = createEngineStatus(app);
  const mode = createModeRestart(app, rail, () => {});

  onSettled(() => void refresh());

  const row = () => rowOf(status(), engineOf(props.node));

  const failed = (message: string) => { rail.commandFailure.show(message, props.node.id, "pane"); };

  const go = async (engine: string) => {
    try {
      await continueCall(app, rail, mode.restartMode, props.node, engine)();
    } catch (error) {
      if (error instanceof Error) failed(plainFailure(error));
      else throw error;
    }
  };

  return (
    <Show when={isOut(row()) ? row() : undefined}>{(out) => {
      const pick = () => status()?.pick ?? null;

      const wait = () => {
        const back = status()?.wait?.back;

        return back === undefined ? copy.limitReached(out().label) : copy.limitBack(out().label, whenText(back));
      };

      return (
        <div class="quota-stop" role="status">
          <Show when={pick()} fallback={<span>{wait()}</span>}>{(next) => <>
            <span>{copy.limitReached(out().label)}</span>
            <BusyButton kind="quiet" busyLabel={copy.continuing} onClick={() => go(next().engine)}>{copy.continueOnEngine(next().label)}</BusyButton>
          </>}</Show>
        </div>
      );
    }}</Show>
  );
};
