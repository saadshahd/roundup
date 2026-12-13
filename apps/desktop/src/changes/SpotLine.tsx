import { For, Show } from "solid-js";
import type { Spot } from "@contracts/agent/Spot";
import { copy } from "./copy";
import { sourceLabel } from "./spots";

export const SpotLine = (props: { spot: Spot }) => <div class="spot-mark" data-surface="diff" data-stale={props.spot.stale ? "true" : undefined} role="note">
  <p><strong>{sourceLabel(props.spot)}</strong> {props.spot.message}</p>
  <Show when={props.spot.stale}><p>{copy.outdated}</p></Show>
</div>;

export const SpotList = (props: { spots: readonly Spot[] }) => <Show when={props.spots.length > 0}>
  <ul class="note-group" aria-label={copy.otherSpots}>
    <For each={props.spots}>{spot => <li>
      <strong>{sourceLabel(spot)}</strong> {copy.repeatPlace(spot.path, spot.start, spot.end)} {spot.message ?? (spot.other && copy.repeatPlace(spot.other.path, spot.other.start, spot.other.end))}
      <Show when={spot.stale}> {copy.outdated}</Show>
    </li>}</For>
  </ul>
</Show>;
