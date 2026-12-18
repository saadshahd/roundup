import { For, Show } from "solid-js";
import { CopyButton } from "../ui/CopyButton";
import { clipboardFailure } from "../app/clipboard";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";

export const RefusedLine = () => {
  const { app, rail, refused } = useConnectedProject();
  const failure = rail.commandFailure;
  const agentName = (id: string) => rail.nodes.find(node => node.id === id)?.name ?? copy.removedAgent;

  return (
    <Show when={refused.programs().length}>{count =>
      <div class="refused-programs">
        <span>{copy.wouldNotStop(count())}</span>
        <For each={refused.programs()}>{program =>
          <div class="held-row">
            <span class="held-content"><span class="held-line">{copy.refusedProgram(program, agentName(program.agent))}</span></span>
            <CopyButton app={app} data-button="quiet" text={`sudo kill -9 ${program.pids.join(" ")}`} onFailure={error => failure.show(clipboardFailure("copy", error), null)}>{copy.copySudoKill}</CopyButton>
          </div>}
        </For>
      </div>}
    </Show>
  );
};
