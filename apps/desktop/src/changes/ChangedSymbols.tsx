import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { createMemo, For, Show } from "solid-js";
import { copy } from "./copy";
import type { CallPathsState, Line } from "./callPaths";
import type { ModuleGroup } from "./modules";

export const TraceLine = (props: { line: Line; calls: CallPathsState }) => <p data-state={props.line.state}>
  {props.line.state === "tracing" ? copy.tracing(copy.languageName(props.line.language))
    : props.line.state === "untraced" ? copy.languageNotTraced(copy.languageName(props.line.language), props.line.files)
    : props.line.state === "noServer" ? copy.noServer(copy.languageName(props.line.language), props.line.files)
    : props.line.state === "failed" ? copy.traceFailed(copy.languageName(props.line.language))
    : copy.changedSinceTraced}
  <Show when={props.line.action}>{action => <> <IconButton aria-label={action() === "retry" ? copy.retry : copy.trace} onClick={() => props.calls.trace(props.line.language)}><Icon name={action() === "retry" ? "rotate-cw" : "workflow"} /></IconButton></>}</Show>
  <Show when={props.line.state === "failed"}> <span class="flow-cause">{props.line.cause}</span></Show>
</p>;

export const SymbolStates = (props: { item: ModuleGroup; calls: CallPathsState }) => {
  const named = createMemo(() => new Set(props.calls.done().flatMap(answer => answer.symbols.map(symbol => symbol.path))));
  const unfinished = createMemo(() => props.item.files.some(file => !named().has(file.path)) ? props.calls.lines().filter(line => line.state !== "noServer" && line.state !== "dim") : []);
  const dimmed = createMemo(() => props.calls.dim().some(answer => answer.symbols.some(symbol => props.item.files.some(file => file.path === symbol.path))));

  return <Show when={unfinished().length > 0 || dimmed()}>
    <section class="flow-states changed-symbols">
      <For each={unfinished()}>{line => <TraceLine line={line} calls={props.calls} />}</For>
      <Show when={dimmed()}><p>{copy.changedSinceTraced}</p></Show>
    </section>
  </Show>;
};
