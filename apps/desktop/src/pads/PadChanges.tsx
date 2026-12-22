import { diffLines } from "diff";
import type { JSX } from "@solidjs/web";
import type { PadRow } from "@contracts/pad/PadRow";
import { createEffect, createSignal, For, Show, type Accessor } from "solid-js";
import { failureOf } from "../app/failureOf";
import { copy } from "./copy";
import { focusTarget, provideFocusTarget } from "../keys/focus";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { wholeWord } from "./nameLine";
import { useConnectedProject } from "../state/connectedProject";
import { usePadRead } from "./padRead";
import type { PadList } from "./padList";

export const lines = { diff: diffLines };

const rows = (value: string) => value.replace(/\n$/, "").split("\n");

const PadChanges = (props: { before: string | null; after: string }) => {
  const parts = () => props.before === null ? [] : lines.diff(props.before, props.after).filter(part => part.added || part.removed);

  return (
    <section class="pad-changes" aria-label={copy.changesSince}>
      <div class="pad-changes-scroll">
        <Show when={props.before !== null} fallback={<p class="pad-changes-none">{copy.noEarlierVersion}</p>}>
          <For each={parts()}>{part => (
            <div class="pad-changes-hunk">
              <For each={rows(part.value)}>{row => (
                <pre class="pad-changes-part" data-change={part.added ? "added" : "removed"}>{part.added ? <ins>{row}</ins> : <del>{row}</del>}</pre>
              )}</For>
            </div>
          )}</For>
        </Show>
      </div>
    </section>
  );
};

export const usePadChanges = (list: PadList, initial: Pick<PadRow, "incarnation" | "revision">, pads: Accessor<readonly PadRow[]>, onFailure: (message: string) => void) => {
  const padRead = usePadRead(list);
  const connected = useConnectedProject();

  const [after, setAfter] = createSignal<string | null>(null);
  const [diffing, setDiffing] = createSignal(false);

  const changed = () => {
    const pad = pads().find(one => one.incarnation === initial.incarnation);

    return pad !== undefined && pad.revision > initial.revision && padRead.mark(pad) === "changed" ? pad : null;
  };

  createEffect(changed, pad => { if (!pad) setDiffing(false); });

  createEffect(() => diffing() ? changed() : null, pad => {
    if (!pad) {
      setAfter(null);

      return;
    }

    void failureOf(async () => { setAfter((await connected.app.rpc("pad.read", { name: pad.name })).text); }).then(message => {
      if (message !== null) { setDiffing(false); onFailure(message); }
    });
  });

  const showing = () => diffing() && changed() !== null && after() !== null;

  return { changed, diffing, setDiffing, after, showing, kept: padRead.kept };
};

export type Changes = ReturnType<typeof usePadChanges>;

export const PadChangesAction = (props: { changes: Changes }) => {
  let button: HTMLElement | undefined;

  provideFocusTarget("pad.changes", () => button);

  return (
    <Show when={props.changes.changed()}>
      <IconButton ref={(element: HTMLElement) => { button = element; }} aria-label={copy.changesSince} aria-pressed={props.changes.diffing() ? "true" : "false"} style={wholeWord} onClick={() => { props.changes.setDiffing(!props.changes.diffing()); queueMicrotask(() => focusTarget("pad.changes")?.focus()); }}><Icon name="diff" /></IconButton>
    </Show>
  );
};

export const PadChangesView = (props: { changes: Changes; children: JSX.Element }) => (
  <>
    <Show when={props.changes.diffing() && props.changes.changed()}>
      {pad => <Show when={props.changes.after() !== null}><PadChanges before={props.changes.kept(pad())} after={props.changes.after() ?? ""} /></Show>}
    </Show>
    <div style={{ display: props.changes.showing() ? "none" : "contents" }}>{props.children}</div>
  </>
);
