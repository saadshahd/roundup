import { createSignal, Show } from "solid-js";
import { failureOf } from "../app/failureOf";
import { Icon } from "../ink/Icon";
import { useConnectedProject } from "../state/connectedProject";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { usePadList } from "./padList";

export const PadKeep = (props: { name: string; home: string | null; kept: boolean; onFailure: (message: string) => void }) => {
  const connected = useConnectedProject();
  const list = usePadList();
  const [busy, setBusy] = createSignal(false);
  const kept = () => list.pads().find(pad => pad.name === props.name)?.kept ?? props.kept;
  const workstream = () => connected.rail.nodes.find(node => node.kind === "workstream" && node.id === props.home)?.name ?? connected.project.name;

  const set = async (value: boolean) => {
    setBusy(true);

    const app = connected.app;
    const name = props.name;

    const message = await failureOf(async () => { await app.rpc("pad.keep", { name, kept: value }); });

    setBusy(false);

    if (message !== null) props.onFailure(copy.failed(value ? copy.keep : copy.unkeep, message));
  };

  return (
    <Tip kind="changing" text={props.home === null ? copy.leavesUnopened : copy.leavesWhenSettles(workstream())} disabled={kept()}>{trigger =>
      <button {...trigger()} type="button" class="pad-keep-chip" data-kept={String(kept())} aria-pressed={kept() ? "true" : "false"} disabled={busy()} onClick={() => void set(!kept())}>
        <span class="pad-keep-mark"><span class="pad-keep-bookmark"><Icon name="bookmark" filled={kept()} /></span><Show when={kept()}><span class="pad-keep-x"><Icon name="x" /></span></Show></span>
        {kept() ? copy.kept : copy.keep}
      </button>
    }</Tip>
  );
};
