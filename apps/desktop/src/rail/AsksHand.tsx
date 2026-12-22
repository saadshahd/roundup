import { Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { activationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { AsksDrawer, asksSurface } from "../drawer/AsksDrawer";
import type { RailTopology } from "../state/railTopology";
import { openAskCount } from "../state/cardAsks";
import { copy } from "./copy";

export const AsksHand = (props: { node: RailNode; topology: RailTopology }) => {
  const { drawer, project } = useConnectedProject();
  const count = () => openAskCount(props.topology, props.node);

  const toggle = (event: MouseEvent) => {
    event.stopPropagation();

    const kind = asksSurface(props.node.id);

    if (drawer.content() !== null && drawer.surface()?.kind === kind) drawer.close(activationSource(event));
    else drawer.open(() => <AsksDrawer id={props.node.id} />, activationSource(event), { kind, project: project.path });
  };

  return <Show when={count()}>{shown => <button type="button" class="asks-hand" data-no-drag="" data-count={shown()} aria-label={copy.openAsks(shown())} onClick={toggle}><span aria-hidden="true">{copy.asksHand}</span> {shown()}</button>}</Show>;
};
