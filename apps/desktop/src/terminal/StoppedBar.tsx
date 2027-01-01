import { Show, createMemo } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { BusyButton } from "../ui/BusyButton";
import { Tip } from "../ui/Tip";
import { CopyButton } from "../ui/CopyButton";
import { clipboardFailure } from "../app/clipboard";
import { createAgentRestart } from "../rail/menu/agentRestart";
import { createModeRestart } from "../rail/menu/modeRestart";
import { railCommand } from "../rail/railCommands";
import { isMode } from "../rail/layout";
import { isAsleep, isYolo } from "../state/doorNode";
import { useConnectedProject } from "../state/connectedProject";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { QuotaStop } from "./QuotaStop";
import { copy } from "./copy";

export const StoppedBar = (props: { selected: () => RailNode | null }) => {
  const { rail } = useConnectedProject();

  const ended = createMemo(() => {
    const node = props.selected();

    return node && !isAsleep(node) && rail.exitOf(node) !== null ? node : null;
  });

  const stopped = createMemo(() => {
    const node = ended();
    const overview = node?.kind === "agent" ? node.overview : undefined;

    return node && overview !== undefined ? { node, id: overview.id, readAt: overview.read_at } : null;
  });

  const quota = createMemo(() => {
    const node = ended();

    return node?.kind === "agent" || node?.kind === "workstream" ? node : null;
  });

  return <>
    <Show when={stopped()}>{(s) => <Bar node={s().node} id={s().id} readAt={s().readAt} />}</Show>
    <Show when={quota()}>{(node) => <QuotaStop node={node()} />}</Show>
  </>;
};

const Bar = (props: { node: RailNode; id: string; readAt: number | undefined }) => {
  const { app, rail } = useConnectedProject();
  const failed = (message: string, item?: string) => { rail.commandFailure.show(message, item ?? null, "pane"); };

  const { restart } = createAgentRestart(app, rail, failed);
  const mode = createModeRestart(app, rail, () => {});
  const now = useDisplayNow(() => true);
  const idTip = () => props.readAt === undefined ? props.id : `${props.id} · ${copy.readAgo(railAge(props.readAt * 1000, now()))}`;

  const fork = async () => {
    const outcome = await railCommand(rail, { item: props.node.id, call: () => app.rpc("agent.offshoot", { id: props.node.id }), terminals: true });

    if (outcome.kind === "applied") rail.select(outcome.value.id);
  };

  const again = async () => {
    if (isMode(props.node)) await mode.restartMode(props.node.id);
    else await restart(props.node, isYolo(props.node) ? "yolo" : "normal");
  };

  return (
    <div class="stopped-bar" role="group" aria-label={copy.conversationBar}>
      <Tip kind="changing" text={idTip()}>
        {(trigger) => <span {...trigger()} class="stopped-bar-id">{copy.conversationId(props.id)}</span>}
      </Tip>
      <CopyButton data-button="quiet" app={app} text={props.id} identity={props.node.id} onFailure={error => { failed(clipboardFailure("copy", error), props.node.id); }}>{copy.copy}</CopyButton>
      <BusyButton kind="quiet" busyLabel={copy.forking} onClick={fork}>{copy.fork}</BusyButton>
      <BusyButton kind="quiet" busyLabel={copy.restarting} onClick={again}>{copy.restart}</BusyButton>
    </div>
  );
};
