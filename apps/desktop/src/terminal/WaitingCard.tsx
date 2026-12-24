import { createMemo, createSignal, flush, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { useConnectedProject } from "../state/connectedProject";
import { useDisplayNow } from "../state/clock";
import { usePadList } from "../pads/padList";
import { age } from "../shelf/Age";
import { copy } from "./copy";
import { waitingAsk, waitingRecord } from "./waitingAsk";
import "./waitingCard.css";

export const WaitingCard = (props: { selected: RailNode | null }) => {
  const { rail } = useConnectedProject();
  const pads = usePadList();

  const view = createMemo(() => {
    const node = props.selected;
    const status = node?.kind === "agent" ? node.status : null;

    if (node?.kind !== "agent" || status?.kind !== "needs-you" || status.waiting?.stop === true || node.terminal_id === null || rail.exitOf(node) !== null || rail.dismissed(node)) return null;

    return { ...waitingRecord(node), name: node.name, since: status.since, wait: `${node.id}:${status.since}`, ask: waitingAsk(node, rail.terminals(), pads.pads()) };
  });

  const now = useDisplayNow(() => false);
  const [folded, setFolded] = createSignal<string | null>(null);
  let pill: HTMLButtonElement | undefined;
  let collapse: HTMLButtonElement | undefined;

  return (
    <Show when={view()}>
      {card => (
        <Show
          when={folded() !== card().wait}
          fallback={<button type="button" data-button="quiet" class="word waiting-pill" data-waiting="pill" ref={pill} onClick={() => { setFolded(null); flush(); collapse?.focus(); }}>{card().ask || copy.pillFallback(card().name)}</button>}
        >
          <section class="waiting-card" data-waiting="card" aria-label={copy.waitingCard(card().name)}>
            <header class="waiting-card-head">
              <span class="waiting-card-tag" data-weight={card().weight}>{card().weight === "quick" ? copy.quick : copy.deep}</span>
              <span class="waiting-card-name">{card().name}</span>
              <span class="waiting-card-age">{age(card().since, now())}</span>
              <IconButton class="waiting-card-collapse" aria-label={copy.collapseCard} ref={collapse} onClick={() => { setFolded(card().wait); flush(); pill?.focus(); }}><Icon name="minimize" /></IconButton>
            </header>
            <Show when={card().ask}><p class="waiting-card-ask" dir="auto">{card().ask}</p></Show>
            <Show when={card().keys}><p class="waiting-card-keys" dir="auto">{card().keys}</p></Show>
          </section>
        </Show>
      )}
    </Show>
  );
};
