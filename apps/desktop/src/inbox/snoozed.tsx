import { createEffect, createMemo, For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useConnectedProject } from "../state/connectedProject";
import { createSnooze, SnoozePicker } from "../rail/SnoozePicker";
import { queueFocus } from "../keys/focus";
import { copy } from "./copy";
import { snoozedOf } from "./rows";
import type { AgentRow } from "./InboxRow";

const focusMoved = (inbox: Element | null | undefined, id: string) => queueFocus(() => {
  const row = inbox?.querySelector<HTMLElement>(`[data-row="a:${id}"]`);

  if (document.activeElement && document.activeElement !== document.body) return;

  (row?.querySelector<HTMLElement>(".inbox-actions button") ?? row?.querySelector<HTMLElement>(".inbox-row"))?.focus({ preventScroll: true });
});

export const createInboxSnooze = (fail: (key: string, message: string | null) => void) => {
  const connected = useConnectedProject();
  const snoozer = createSnooze(connected, (message, id) => fail(`a:${id}`, message), () => undefined);
  let inbox: Element | null = null;
  const rows = createMemo((): AgentRow[] => snoozedOf(connected.rail.nodes, connected.rail.dismissed).map(node => ({ key: `a:${node.id}`, node, arrived: false, snoozed: true })));

  let pending: { id: string; snoozed: boolean } | null = null;

  createEffect(() => rows().map(row => row.key), keys => {
    if (pending && keys.includes(`a:${pending.id}`) === pending.snoozed) {
      const { id } = pending;

      pending = null;
      focusMoved(inbox, id);
    }
  });

  const refocus = (id: string, snoozed: boolean) => {
    if (rows().some(row => row.key === `a:${id}`) === snoozed) focusMoved(inbox, id);
    else pending = { id, snoozed };
  };

  return {
    rows,
    actions: {
      snooze: (row: AgentRow, anchor: HTMLElement) => { inbox = anchor.closest(".inbox");

 if (row.node) snoozer.open(row.node.id, anchor); },
      unsnooze: (row: AgentRow) => { const id = row.node?.id;

 if (id) void snoozer.unsnooze(id).then(() => refocus(id, false)); },
    },
    refocus,
    inboxRoot: (element: Element | null) => { inbox = element; },
    snoozer,
  };
};

export const SnoozedSection = (props: { snoozing: ReturnType<typeof createInboxSnooze>; agentRow: (id: string) => JSX.Element }) => <>
  <SnoozePicker target={props.snoozing.snoozer.target()} close={props.snoozing.snoozer.close} choose={(id, until) => { void props.snoozing.snoozer.snooze(id, until).then(() => props.snoozing.refocus(id, true)); }} />
  <Show when={props.snoozing.rows().length > 0}><div class="inbox-group" data-snoozed ref={element => { props.snoozing.inboxRoot(element.closest(".inbox")); }} role="group" aria-labelledby="inbox-snoozed"><p id="inbox-snoozed" class="inbox-group-head">{copy.snoozed}</p><ul class="inbox-list">
    <For each={props.snoozing.rows().flatMap(row => row.node ? [row.node.id] : [])}>{id => props.agentRow(id)}</For>
  </ul></div></Show>
</>;
