import { createSignal, For, Show } from "solid-js";
import type { LinkContent } from "@contracts/link/LinkContent";
import type { RestoreItem } from "@contracts/link/RestoreItem";
import { plainFailure } from "../app/refusalCopy";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { applying } from "../app/pending";
import { createMessageToast } from "../ink/messageToast";
import { KindGlyph } from "../ink/KindGlyph";
import { linkCopy } from "./copy";

type Restore = Extract<LinkContent, { kind: "restore" }>;

export const RestoreHost = (props: { content: Restore }) => {
  const { app } = useConnectedProject();
  const [restored, setRestored] = createSignal<ReadonlySet<string>>(new Set());
  const [failure, setFailure] = createSignal<string | null>(null);
  const items = () => props.content.items.map((item): RestoreItem => restored().has(item.operation) ? { ...item, restorable: false } : item);
  const offered = () => items().filter(item => item.restorable);

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const restore = async () => {
    const { project } = props.content;
    const done = new Set<string>();

    setFailure(null);

    try {
      for (const { kind, operation } of offered()) {
        if (done.has(operation)) continue;

        const sent = await (kind === "agent" ? applying(() => app.rpc("rail.restore", { project, operation }))
          : kind === "todo" ? applying(() => app.rpc("todo.restore", { operation }))
          : applying(() => app.rpc("pad.restore", { project, operation })));

        if (sent.kind !== "applied") throw sent.error;
        done.add(operation);
      }
    } catch (error) {
      setFailure(error instanceof Error ? plainFailure(error) : String(error));
    }

    setRestored(before => new Set([...before, ...done]));
  };

  return <section class="restore-host" aria-label={linkCopy.restoreTitle}>
    <h2 class="restore-title">{linkCopy.restoreTitle}</h2>
    <ul class="restore-items">
      <For each={items()}>{item => <li class="restore-item" data-gone={item.restorable ? undefined : ""}>
        <KindGlyph decorative kind="idle" />
        <span class="restore-name">{item.name}</span>
        <Show when={!item.restorable}><span class="restore-gone">{linkCopy.restoreGone}</span></Show>
      </li>}</For>
    </ul>
    <Show when={offered().length > 0}>
      <BusyButton class="restore-action" kind="primary" busyLabel={linkCopy.restoringBusy} onClick={restore}>{linkCopy.restoreAction(offered().length)}</BusyButton>
    </Show>
  </section>;
};
