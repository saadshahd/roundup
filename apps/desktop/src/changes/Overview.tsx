import { For, onSettled, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Spot } from "@contracts/agent/Spot";
import { Counts, Name, moduleKey } from "./ChangedTree";
import { copy } from "./copy";
import type { Lens } from "./lens";
import type { Grouped } from "./modules";
import { SpotList } from "./SpotLine";

export const Overview = (props: { corner: JSX.Element; lens: Lens; grouped: Grouped; listed: (path: string) => boolean; spots: readonly Spot[]; choose: (key: string) => void; back: () => void; ready: () => void }) => {
  let pane: HTMLElement | undefined;

  onSettled(() => { props.ready(); });

  const back = (event: KeyboardEvent) => {
    if (event.key !== "Tab" || !event.shiftKey || event.target !== pane?.querySelector("[data-entry]")) return;
    event.preventDefault();
    props.back();
  };

  return <div class="module-pane">
    <header class="module-head"><div class="module-identity" />{props.corner}</header>
    <section class="changes-overview" aria-label={copy.overview} onKeyDown={back} ref={element => { pane = element; }}>
    <Show when={props.grouped.modules.length > 0} fallback={<p>{copy.noChangesIn(copy.lenses[props.lens])}</p>}>
      <ul>
        <For each={props.grouped.modules}>{module => <li>
          <button type="button" class="changes-row row-wash" data-entry={moduleKey(module.name)} onClick={() => props.choose(moduleKey(module.name))}>
            <Name text={module.name} />
            <span class="changes-row-files">{copy.filesCount(module.total)}</span>
            <Show when={module.counted}><Counts added={module.added} removed={module.removed} /></Show>
          </button>
        </li>}</For>
      </ul>
    </Show>
    <SpotList spots={props.spots.filter(spot => !props.listed(spot.path))} />
    </section>
  </div>;
};
