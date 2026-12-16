import { createMemo, For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useConnectedProject } from "../state/connectedProject";
import { createSnooze, SnoozePicker } from "../rail/SnoozePicker";
import { copy } from "./copy";
import { snoozedOf } from "./rows";
import type { AgentRow } from "./InboxRow";

export const createInboxSnooze = (fail: (key: string, message: string | null) => void) => {
  const connected = useConnectedProject();
  const snoozer = createSnooze(connected, (message, id) => fail(`a:${id}`, message), () => undefined);
  const rows = createMemo((): AgentRow[] => snoozedOf(connected.rail.nodes, connected.rail.dismissed).map(node => ({ key: `a:${node.id}`, node, arrived: false, snoozed: true })));

  return {
    rows,
    actions: {
      snooze: (row: AgentRow, anchor: HTMLElement) => { if (row.node) snoozer.open(row.node.id, anchor); },
      unsnooze: (row: AgentRow) => { if (row.node) void snoozer.unsnooze(row.node.id); },
    },
    snoozer,
  };
};

export const SnoozedSection = (props: { snoozing: ReturnType<typeof createInboxSnooze>; agentRow: (id: string) => JSX.Element }) => <>
  <SnoozePicker target={props.snoozing.snoozer.target()} close={props.snoozing.snoozer.close} choose={(id, until) => { void props.snoozing.snoozer.snooze(id, until); }} />
  <Show when={props.snoozing.rows().length > 0}><div class="inbox-group" data-snoozed role="group" aria-labelledby="inbox-snoozed"><p id="inbox-snoozed" class="inbox-group-head">{copy.snoozed}</p><ul class="inbox-list">
    <For each={props.snoozing.rows().flatMap(row => row.node ? [row.node.id] : [])}>{id => props.agentRow(id)}</For>
  </ul></div></Show>
</>;
