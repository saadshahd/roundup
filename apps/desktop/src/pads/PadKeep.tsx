import { Show } from "solid-js";
import { failureOf } from "../app/failureOf";
import { Icon } from "../ink/Icon";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./copy";
import { usePadList } from "./padList";

export const PadKeep = (props: { name: string; home: string | null; kept: boolean; onFailure: (message: string) => void }) => {
  const connected = useConnectedProject();
  const list = usePadList();
  const kept = () => list.pads().find(pad => pad.name === props.name)?.kept ?? props.kept;
  const workstream = () => connected.rail.nodes.find(node => node.kind === "workstream" && node.id === props.home)?.name ?? connected.project.name;

  const set = async (name: string, value: boolean, onFailure: (message: string) => void) => {
    const message = await failureOf(async () => { await connected.app.rpc("pad.keep", { name, kept: value }); });

    if (message !== null) onFailure(copy.failed(value ? copy.keep : copy.unkeep, message));
  };

  return (
    <div class="pad-keep">
      <Show when={kept()} fallback={<>
        <span class="pad-keep-line">{props.home === null ? copy.leavesUnopened : copy.leavesWhenSettles(workstream())}</span>
        <BusyButton kind="quiet" busyLabel={copy.keeping} onClick={() => set(props.name, true, props.onFailure)}>{copy.keep}</BusyButton>
      </>}>
        <span class="pad-keep-line">{copy.kept}</span>
        <BusyButton kind="icon" aria-label={copy.unkeep} busyLabel={copy.unkeeping} onClick={() => set(props.name, false, props.onFailure)}><Icon name="x" /></BusyButton>
      </Show>
    </div>
  );
};
