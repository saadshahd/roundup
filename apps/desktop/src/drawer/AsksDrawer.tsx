import { createMemo, createSignal, For, Show } from "solid-js";
import type { CardAsk } from "@contracts/agent/CardAsk";
import { useConnectedProject } from "../state/connectedProject";
import { TargetText } from "../terminal/TargetText";
import { cardAsksBelow } from "../state/cardAsks";
import { copy } from "./copy";
import "./asks.css";

export const asksSurface = (id: string) => `asks:${id}`;

const NUMBER = /(#\d+)/;

const Where = (props: { text: string; base: string }) => {
  const { app } = useConnectedProject();

  const open = async (number: number) => {
    const found = await app.rpc("github.issueGet", { number }).catch(() => app.rpc("github.prGet", { number }));

    await app.openTarget({ kind: "url", url: found.url });
  };

  return <For each={props.text.split(NUMBER)}>{piece => NUMBER.test(piece)
    ? <a class="target-link" href="#" onClick={event => { event.preventDefault(); event.stopPropagation(); void open(Number(piece.slice(1))); }} onKeyDown={event => event.stopPropagation()}>{piece}</a>
    : <TargetText text={piece} base={props.base} />}</For>;
};

const AskRow = (props: { ask: CardAsk; base: string; whole?: boolean }) => {
  const [whole, setWhole] = createSignal(false);

  return <tr class="asks-row" data-whole={String(whole())} onClick={() => setWhole(each => !each)}>
    <td class="asks-asked"><button type="button" class="asks-words" aria-expanded={whole() ? "true" : "false"}>{props.ask.ask}</button></td>
    <td class="asks-where"><Show when={props.whole ? props.ask.proof : props.ask.where}>{text => <Where text={text()} base={props.base} />}</Show></td>
  </tr>;
};

export const AsksDrawer = (props: { id: string }) => {
  const { rail, project } = useConnectedProject();
  const node = () => rail.nodes.find(each => each.id === props.id);
  const groups = createMemo(() => cardAsksBelow(rail.topology(), props.id, node()));
  const [showDone, setShowDone] = createSignal(false);
  const base = (each: { worktree?: { path: string } | null }) => each.worktree?.path ?? project.path;
  const open = (asks: CardAsk[]) => asks.filter(ask => ask.state === "open");
  const done = () => groups().flatMap(group => group.asks.filter(ask => ask.state === "done").map(ask => ({ ask, node: group.node })));

  return <section class="asks-drawer" data-row={props.id}>
    <h2 class="asks-title">{node()?.name}</h2>
    <table class="asks-table">
      <colgroup><col style={{ width: "60%" }} /><col style={{ width: "40%" }} /></colgroup>
      <thead><tr><th scope="col">{copy.youAsked}</th><th scope="col">{copy.whereItIs}</th></tr></thead>
      <tbody>
        <For each={groups()}>{group => <Show when={open(group.asks).length}>
          <Show when={groups().length > 1}><tr class="asks-agent"><th colspan={2} scope="colgroup">{group.node.name}</th></tr></Show>
          <For each={open(group.asks)}>{ask => <AskRow ask={ask} base={base(group.node.kind === "agent" ? group.node : {})} />}</For>
        </Show>}</For>
      </tbody>
    </table>
    <Show when={done().length}>{count => <>
      <button type="button" class="asks-done" data-count={count()} aria-expanded={showDone() ? "true" : "false"} onClick={() => setShowDone(each => !each)}>{copy.done(count())}</button>
      <Show when={showDone()}><table class="asks-table asks-done-list"><colgroup><col style={{ width: "60%" }} /><col style={{ width: "40%" }} /></colgroup><tbody>
        <For each={done()}>{each => <AskRow ask={each.ask} base={base(each.node.kind === "agent" ? each.node : {})} whole />}</For>
      </tbody></table></Show>
    </>}</Show>
  </section>;
};
