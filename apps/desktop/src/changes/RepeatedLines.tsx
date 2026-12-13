import { createEffect, createSignal, Show } from "solid-js";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { SpotPlace } from "@contracts/agent/SpotPlace";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { reply } from "./notes";

type Excerpt = { kind: "text"; text: string } | { kind: "none" } | { kind: "failed"; cause: string };

const linesOf = (text: string, start: number, end: number) => text.split("\n").slice(start - 1, end).join("\n");

const body = (each: Excerpt) => each.kind === "text" ? <pre class="repeat-excerpt">{each.text}</pre> : each.kind === "none" ? <p>{copy.noTextToShow}</p> : <p>{each.cause}</p>;

export const RepeatedLines = (props: { id: string; other: SpotPlace; to: CompareTarget; open: (path: string, at: { side: "new"; line: number }) => void }) => {
  const { app } = useConnectedProject();
  const [shown, setShown] = createSignal(false);
  const [excerpt, setExcerpt] = createSignal<Excerpt>();
  const place = () => copy.repeatPlace(props.other.path, props.other.start, props.other.end);

  const read = async (id: string, to: CompareTarget, at: SpotPlace) => {
    const result = await reply(() => app.rpc("agent.compareFile", { id, path: at.path, to }));

    if (result.kind !== "ok") return setExcerpt({ kind: "failed", cause: result.text });

    const side = result.value.new.kind === "text" ? result.value.new : result.value.old;

    return setExcerpt(side.kind === "text" ? { kind: "text", text: linesOf(side.text, at.start, at.end) } : { kind: "none" });
  };

  createEffect(shown, on => {
    if (on && (excerpt()?.kind === undefined || excerpt()?.kind === "failed")) void read(props.id, props.to, props.other);
  });

  return <div class="repeat-mark" data-surface="diff">
    <button type="button" data-button="quiet" aria-expanded={shown() ? "true" : "false"} onClick={() => setShown(!shown())}>{copy.repeatsAt(place())}</button>
    <Show when={shown()}>
      <div class="repeat-place" role="group" aria-label={place()}>
        <button type="button" data-button="quiet" aria-label={copy.openRepeat(place())} onClick={() => props.open(props.other.path, { side: "new", line: props.other.start })}>{place()}</button>
        <div role="status"><Show when={excerpt()} keyed>{each => body(each)}</Show></div>
      </div>
    </Show>
  </div>;
};
