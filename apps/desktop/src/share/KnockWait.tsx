import "./share.css";
import { For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./copy";

const ended = (state: OpenKnock["state"]) => state === "denied" || state === "cancelled" || state === "failed";

/** SH24: the Guest's wait on their own Mac; the 4 words are read aloud to the owner, who compares them. */
export const KnockWait = (props: { knock: OpenKnock; workstream: string; owner: string; onCancel: () => Promise<void> }): JSX.Element => (
  <section class="share-knock" aria-label={copy.knockTitle(props.workstream)}>
    <h2 class="share-knock-title">{copy.knockTitle(props.workstream)}</h2>
    <Show when={props.knock.state === "proving" || props.knock.state === "waiting"}>
      <p class="share-knock-key">{props.knock.key === null ? copy.signing : copy.signedWith(props.knock.key)}</p>
    </Show>
    <Show when={props.knock.state === "waiting" && props.knock.words}>
      {(words) => (
        <>
          <p>{copy.readTo(props.owner)}</p>
          <ol class="share-knock-words" aria-label={copy.wordsLabel}>
            <For each={words()}>{(word) => <li>{word}</li>}</For>
          </ol>
          <p>{copy.waitingFor(props.owner)}</p>
        </>
      )}
    </Show>
    <Show when={ended(props.knock.state) && props.knock.cause}>
      {(cause) => <p role="status">{cause()}</p>}
    </Show>
    <Show when={props.knock.state === "proving" || props.knock.state === "waiting"}>
      <span class="share-knock-cancel"><BusyButton kind="quiet" busyLabel={copy.cancelling} onClick={props.onCancel}>{copy.cancel}</BusyButton></span>
    </Show>
  </section>
);
