import "./share.css";
import { For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import { KindGlyph } from "../ink/KindGlyph";
import { railAge } from "../shelf/Age";
import { copy } from "./copy";

/** SH25: the Guest's copy of a shared Workstream. A Mac is named only by its chip; only the Guest's own rows open a Terminal. */
export const SharedRows = (props: { shared: ShareCopy; login: string; now: number; onOpen: (agent: string) => void }): JSX.Element => (
  <section class="share-rows" aria-label={props.shared.snapshot.name}>
    <header class="share-rows-head">
      <h2>{props.shared.snapshot.name}</h2>
      <p class="share-rows-meta">{copy.joined(copy.sharedBy(props.shared.snapshot.owner), copy.updated(railAge(props.shared.at, props.now)))}</p>
    </header>
    <ul class="share-rows-list">
      <For each={props.shared.snapshot.agents}>{(agent) => (
        <li class="share-row">
          <Show when={agent.login === props.login} fallback={<span class="share-row-name">{agent.name}</span>}>
            <button type="button" data-button="quiet" class="share-row-name" aria-label={copy.openTerminal(agent.name)} onClick={() => props.onOpen(agent.name)}>{agent.name}</button>
          </Show>
          <span class="share-row-status" data-state={agent.status}><KindGlyph kind={agent.status} /></span>
          <span class="share-chip">{copy.macChip(agent.mac)}</span>
        </li>
      )}</For>
    </ul>
  </section>
);

export const SharedEmpty = (props: { workstream: string; cause: string }): JSX.Element => (
  <section class="share-rows" aria-label={props.workstream}>
    <header class="share-rows-head">
      <h2>{props.workstream}</h2>
      <p class="share-rows-meta">{props.cause}</p>
    </header>
  </section>
);
