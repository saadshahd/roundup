import { Show, createMemo } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { createAgentRestart } from "../rail/menu/agentRestart";
import { useConnectedProject } from "../state/connectedProject";
import { isAsleep, isYolo } from "../state/doorNode";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./copy";

export const AsleepBar = (props: { selected: RailNode | null }) => {
  const { app, rail } = useConnectedProject();
  const { restart } = createAgentRestart(app, rail, (message, item) => { rail.commandFailure.show(message, item ?? null, "pane"); });

  const asleep = createMemo(() => isAsleep(props.selected) ? props.selected : null);

  return <Show when={asleep()}>{node =>
    <div class="stopped-bar" role="group" aria-label={copy.asleepBar}>
      <span class="stopped-bar-id">{copy.asleepBar}</span>
      <BusyButton kind="quiet" busy={rail.launching(node().id)} busyLabel={copy.waking} onClick={() => restart(node(), isYolo(node()) ? "yolo" : "normal")}>{copy.wake}</BusyButton>
    </div>}
  </Show>;
};
