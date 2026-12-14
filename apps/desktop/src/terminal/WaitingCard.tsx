import { createMemo, createSignal, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Icon } from "../ink/Icon";
import { useConnectedProject } from "../state/connectedProject";
import { useDisplayNow } from "../state/clock";
import { usePadList } from "../pads/padList";
import { age } from "../shelf/Age";
import { copy } from "./copy";
import { waitingAsk } from "./waitingAsk";
import "./waitingCard.css";

export const WaitingCard = (props: { selected: RailNode | null }) => {
  const { rail } = useConnectedProject();
  const pads = usePadList();

  const view = createMemo(() => {
    const node = props.selected;
    const status = node?.kind === "agent" ? node.status : null;

    if (node?.kind !== "agent" || status?.kind !== "needs-you" || node.terminal_id === null) return null;

    return { name: node.name, since: status.since, wait: `${node.id}:${status.since}`, ask: waitingAsk(node, rail.terminals(), pads.pads()) };
  });

  const now = useDisplayNow(() => view() !== null);
  const [folded, setFolded] = createSignal<string | null>(null);

  return (
    <Show when={view()}>
      {card => (
        <Show
          when={folded() !== card().wait}
          fallback={<button type="button" data-button="quiet" class="word waiting-pill" data-waiting="pill" onClick={() => setFolded(null)}>{card().ask || `${copy.deep} · ${card().name}`}</button>}
        >
          <section class="waiting-card" data-waiting="card" aria-label={copy.waitingCard(card().name)}>
            <header class="waiting-card-head">
              <span class="waiting-card-tag">{copy.deep}</span>
              <span class="waiting-card-name">{card().name}</span>
              <span class="waiting-card-age">{age(card().since, now())}</span>
              <button type="button" data-button="quiet" class="word waiting-card-collapse" aria-label={copy.collapseCard} onClick={() => setFolded(card().wait)}><Icon name="minus" /></button>
            </header>
            <Show when={card().ask}><p class="waiting-card-ask">{card().ask}</p></Show>
          </section>
        </Show>
      )}
    </Show>
  );
};
