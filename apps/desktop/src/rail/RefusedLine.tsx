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
      <div class="refused-programs" role="group" aria-label={copy.wouldNotStop(count())}>
        <span class="refused-count" role="status">{copy.wouldNotStop(count())}</span>
        <For each={refused.programs()}>{program => {
          const name = copy.refusedName(program);
          const why = () => copy.refusedWhy(program.user, agentName(program.agent));

          return <div class="held-row">
            <span class="held-content"><span>{name}</span><span class="held-line">{why()}</span></span>
            <CopyButton app={app} data-button="quiet" aria-label={copy.copySudoKillFor(program.name, agentName(program.agent))} text={`sudo kill -9 ${program.pids.join(" ")}`} onFailure={error => failure.show(clipboardFailure("copy", error), null)}>{copy.copySudoKill}</CopyButton>
          </div>;
        }}
        </For>
      </div>}
    </Show>
  );
};
